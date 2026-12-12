import { defineStore } from "pinia";
import { api } from "../ipc/tauri";
import type {
  AgentFileAttachment,
  AgentImage,
  AgentMessage,
  AgentRunOptions,
  CommandLogEntry,
  SessionMeta,
} from "../types";
import { useConsoleStore } from "./console";
import { useEditorStore } from "./editor";
import { useUiStore } from "./ui";

/** 展示用消息（带思考过程、工具调用、附件徽标与多模态图片元数据） */
export interface ChatItem {
  role: "user" | "assistant";
  content: string;
  display?: string;
  thinking?: string;
  badges?: { kind: "skill" | "file"; label: string; sub?: string }[];
  images?: AgentImage[];
  tool?: { name: string; args: Record<string, string>; result: string; rejected?: boolean };
}

/** AI 流式增量帧合并缓冲（避免高频 SSE 块逐包触发 Vue 重绘与 Markdown 渲染） */
let pendingDelta = "";
let pendingThink = "";
let streamFlushRaf: number | null = null;

/** AI Agent 薄状态层：所有重提示词/Skill/工具循环/压缩逻辑均由 lib/agentRunner.ts 按需懒加载 */
export const useAgentStore = defineStore("agent", {
  state: () => ({
    localEngine: null as { id: string; name: string; acp: boolean } | null,
    turnId: 0,
    cancelLocal: null as (() => void) | null,
    sessionId: "",
    title: "",
    items: [] as ChatItem[],
    sessions: [] as SessionMeta[],
    streaming: false,
    streamText: "",
    streamThinking: "",
    error: "",
    activeStep: null as { step: number; max: number; tool: string } | null,
    hitLoopLimit: false,
    lastCommandLog: [] as CommandLogEntry[],
    /** 外部面板（文件树 / 笔记清单等）一键送入 AI 输入框的待挂载文件队列 */
    queuedFiles: [] as AgentFileAttachment[],
    contextSelection: null as {
      name: string;
      path: string;
      text: string;
      from: number;
      to: number;
    } | null,
    pendingCommand: null as {
      command: string;
      thought: string;
      resolve: (ok: boolean) => void;
    } | null,
    pendingEdit: null as {
      path: string;
      description: string;
      diff: string;
      newContent: string;
      resolve: (ok: boolean) => void;
    } | null,
    pendingTeam: null as {
      teamId: string;
      thought: string;
      resolve: (ok: boolean) => void;
    } | null,
    runningTeamId: "",
    _detachTeamWait: null as (() => void) | null,
    _streamId: 0,
    _cmdIds: new Set<number>(),
    lastStarted: null as { id: number; pid: number; command: string } | null,
    stopped: false,
    _bound: false,
    _streamResolvers: {} as Record<
      number,
      { resolve: (text: string) => void; reject: (err: unknown) => void }
    >,
    _earlyStreamEvents: {} as Record<
      number,
      { deltas: string[]; thinking: string[]; done?: string; error?: string; ts: number }
    >,
  }),
  getters: {
    contextChars: (s) => s.items.reduce((sum, it) => sum + it.content.length, 0),
  },
  actions: {
    _flushStreamBuffers() {
      if (streamFlushRaf !== null) {
        if (typeof cancelAnimationFrame === "function") cancelAnimationFrame(streamFlushRaf);
        streamFlushRaf = null;
      }
      if (pendingThink) {
        this.streamThinking += pendingThink;
        pendingThink = "";
      }
      if (pendingDelta) {
        this.streamText += pendingDelta;
        pendingDelta = "";
      }
    },
    _scheduleStreamFlush() {
      if (streamFlushRaf !== null) return;
      if (typeof requestAnimationFrame === "function" && !document.hidden) {
        streamFlushRaf = requestAnimationFrame(() => {
          streamFlushRaf = null;
          this._flushStreamBuffers();
        });
      } else {
        streamFlushRaf = window.setTimeout(() => {
          streamFlushRaf = null;
          this._flushStreamBuffers();
        }, 32);
      }
    },
    _pruneEarlyEvents() {
      const now = Date.now();
      for (const k of Object.keys(this._earlyStreamEvents)) {
        const nid = Number(k);
        if (now - this._earlyStreamEvents[nid].ts > 30_000) delete this._earlyStreamEvents[nid];
      }
    },
    bindEvents() {
      if (this._bound) return;
      this._bound = true;
      void api.onAgentDelta((e) => {
        if (e.id === this._streamId) {
          pendingDelta += e.text;
          this._scheduleStreamFlush();
        } else if (!this._streamResolvers[e.id]) {
          (this._earlyStreamEvents[e.id] ??= { deltas: [], thinking: [], ts: Date.now() }).deltas.push(
            e.text,
          );
        }
      });
      void api.onAgentThinking((e) => {
        if (e.id === this._streamId) {
          pendingThink += e.text;
          this._scheduleStreamFlush();
        } else if (!this._streamResolvers[e.id]) {
          (
            this._earlyStreamEvents[e.id] ??= { deltas: [], thinking: [], ts: Date.now() }
          ).thinking.push(e.text);
        }
      });
      void api.onAgentDone((e) => {
        if (e.id === this._streamId) this._flushStreamBuffers();
        const waiter = this._streamResolvers[e.id];
        if (waiter) {
          delete this._streamResolvers[e.id];
          delete this._earlyStreamEvents[e.id];
          waiter.resolve(e.text);
        } else {
          (this._earlyStreamEvents[e.id] ??= { deltas: [], thinking: [], ts: Date.now() }).done =
            e.text;
        }
      });
      void api.onAgentError((e) => {
        if (e.id === this._streamId) this._flushStreamBuffers();
        const errMsg = ("error" in e && e.error) || "AI 请求失败";
        const waiter = this._streamResolvers[e.id];
        if (waiter) {
          delete this._streamResolvers[e.id];
          delete this._earlyStreamEvents[e.id];
          waiter.reject(errMsg);
        } else {
          (this._earlyStreamEvents[e.id] ??= { deltas: [], thinking: [], ts: Date.now() }).error =
            errMsg;
        }
      });
    },

    async run(userText: string, opts?: AgentRunOptions) {
      if (this.streaming) return;
      const turn = ++this.turnId;
      this.streaming = true;
      this.stopped = false;
      this.error = "";
      this.streamText = "";
      this.streamThinking = "";
      this.hitLoopLimit = false;
      this.activeStep = null;
      this.lastCommandLog = [];
      try {
        const { executeAgentTurn } = await import("../lib/agentRunner");
        if (turn === this.turnId) await executeAgentTurn(this, userText, opts);
      } catch (e) {
        if (turn === this.turnId && !this.stopped) this.error = String(e);
      } finally {
        if (turn !== this.turnId) return;
        this.streaming = false;
        this.streamText = "";
        this.streamThinking = "";
        this.activeStep = null;
      }
    },

    async compact() {
      if (this.streaming || this.items.length < 2) return;
      const turn = ++this.turnId;
      this.streaming = true;
      this.stopped = false;
      this.error = "";
      this.streamText = "";
      this.streamThinking = "";
      this.activeStep = { step: 1, max: 1, tool: "compact" };
      try {
        const { executeAgentCompact } = await import("../lib/agentRunner");
        if (turn === this.turnId) await executeAgentCompact(this);
      } catch (e) {
        if (turn === this.turnId && !this.stopped) this.error = String(e);
      } finally {
        if (turn !== this.turnId) return;
        this.streaming = false;
        this.streamText = "";
        this.streamThinking = "";
        this.activeStep = null;
      }
    },

    async streamOnce(messages: AgentMessage[], system: string): Promise<string> {
      this.bindEvents();
      this._pruneEarlyEvents();
      pendingDelta = "";
      pendingThink = "";
      const id = await api.agentChatStream(messages, system);
      this._streamId = id;
      const early = this._earlyStreamEvents[id];
      if (early) {
        if (early.thinking.length > 0) this.streamThinking += early.thinking.join("");
        if (early.deltas.length > 0) this.streamText += early.deltas.join("");
        if (early.error !== undefined) {
          delete this._earlyStreamEvents[id];
          throw new Error(early.error);
        }
        if (early.done !== undefined) {
          const text = early.done;
          delete this._earlyStreamEvents[id];
          return text;
        }
      }
      if (this.stopped) {
        void api.agentCancel(id);
        throw new Error("已取消");
      }
      return new Promise<string>((resolve, reject) => {
        this._streamResolvers[id] = { resolve, reject };
      });
    },

    gateCommand(command: string, thought: string): Promise<boolean> {
      return new Promise((resolve) => {
        this.pendingCommand = { command, thought, resolve };
      });
    },
    resolveCommand(ok: boolean) {
      this.pendingCommand?.resolve(ok);
      this.pendingCommand = null;
    },
    async gateEdit(path: string, newContent: string, description: string): Promise<boolean> {
      let diff = "";
      try {
        diff = (await api.diffPreview(path, newContent)) || "（内容没有变化）";
      } catch (e) {
        diff = `（无法生成 diff 预览：${String(e)}）`;
      }
      const ok = await new Promise<boolean>((resolve) => {
        this.pendingEdit = { path, description, diff, newContent, resolve };
      });
      if (ok) {
        try {
          await api.writeTextFile(path, newContent);
          useEditorStore().reloadDoc(path, newContent);
        } catch (e) {
          window.setTimeout(() => {
            this.error = `写入文件失败：${String(e)}`;
          }, 0);
          return false;
        }
      }
      return ok;
    },
    resolveEdit(ok: boolean) {
      const p = this.pendingEdit;
      this.pendingEdit = null;
      p?.resolve(ok);
    },
    gateTeam(teamId: string, thought: string): Promise<boolean> {
      return new Promise((resolve) => {
        this.pendingTeam = { teamId, thought, resolve };
      });
    },
    resolveTeam(ok: boolean) {
      const p = this.pendingTeam;
      this.pendingTeam = null;
      p?.resolve(ok);
    },
    detachRunningTeam() {
      this._detachTeamWait?.();
    },
    stop() {
      this.turnId++;
      this.cancelLocal?.();
      this.cancelLocal = null;
      pendingDelta = "";
      pendingThink = "";
      if (streamFlushRaf !== null) {
        if (typeof cancelAnimationFrame === "function") cancelAnimationFrame(streamFlushRaf);
        streamFlushRaf = null;
      }
      this.stopped = true;
      this.streaming = false;
      this.streamText = "";
      this.streamThinking = "";
      this.activeStep = null;
      if (this._streamId) {
        const id = this._streamId;
        this._streamId = 0;
        void api.agentCancel(id);
        const waiter = this._streamResolvers[id];
        if (waiter) {
          delete this._streamResolvers[id];
          waiter.reject(new Error("已取消"));
        }
        delete this._earlyStreamEvents[id];
      }
      if (this.pendingCommand) this.resolveCommand(false);
      if (this.pendingEdit) this.resolveEdit(false);
      if (this.pendingTeam) this.resolveTeam(false);
      if (this._detachTeamWait) this.detachRunningTeam();
      this.runningTeamId = "";
    },
    stopProcess(id: number) {
      useConsoleStore().stop(id);
    },

    async refreshSessions() {
      const turn = this.turnId;
      try {
        const sessions = await api.agentSessionsList();
        if (turn === this.turnId) this.sessions = sessions;
      } catch {
        if (turn === this.turnId) this.sessions = [];
      }
    },
    newSession() {
      this.stop();
      this.sessionId = `s${Date.now()}`;
      this.title = "";
      this.items = [];
      this.error = "";
      this.hitLoopLimit = false;
    },
    async loadSession(id: string) {
      this.stop();
      const turn = this.turnId;
      const [doc, { rebuildSessionItems }] = await Promise.all([
        api.agentSessionLoad(id),
        import("../lib/agentRunner"),
      ]);
      if (turn !== this.turnId) return;
      this.sessionId = doc.id;
      this.title = doc.title;
      this.hitLoopLimit = false;
      this.items = rebuildSessionItems(doc.messages);
    },
    async saveSession() {
      if (this.items.length < 2) return;
      if (!this.sessionId) this.sessionId = `s${Date.now()}`;
      try {
        await api.agentSessionSave({
          id: this.sessionId,
          title: this.title || "会话",
          updated: new Date().toISOString(),
          messages: this.items.map((it) => ({
            role: it.role,
            content: it.content,
            ...(it.images?.length ? { images: it.images } : {}),
          })),
        });
        await this.refreshSessions();
      } catch {
        /* 保存失败不影响对话 */
      }
    },
    async deleteSession(id: string) {
      await api.agentSessionDelete(id);
      if (id === this.sessionId) this.newSession();
      await this.refreshSessions();
    },
    openPanel() {
      const ui = useUiStore();
      ui.rightVisible = true;
      ui.rightTab = "ai";
    },
    /** 从文件树 / 笔记清单等面板一键把文件、笔记或目录送入 AI 对话输入框上下文 */
    attachFiles(files: AgentFileAttachment[]) {
      if (!files.length) return;
      const next = [...this.queuedFiles];
      for (const f of files) {
        if (!next.some((x) => x.path === f.path)) next.push(f);
      }
      this.queuedFiles = next;
      this.openPanel();
    },
    setSelectionContext(ctx: {
      name: string;
      path: string;
      text: string;
      from: number;
      to: number;
    } | null) {
      if (!ctx || !ctx.text.trim() || ctx.text.length > 20000) {
        if (!ctx || !ctx.text.trim()) this.contextSelection = null;
        return;
      }
      this.contextSelection = ctx;
    },
    clearSelectionContext() {
      this.contextSelection = null;
    },
  },
});
