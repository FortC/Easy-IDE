import { defineStore } from "pinia";
import { useVaultStore } from "./vault";
import { useSettingsStore } from "./settings";
import { api } from "../ipc/tauri";
import type { AiCliStatus, TeamRunDoc, TeamTaskDoc } from "../types";

function stampNow(): string {
  const d = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function makeId(prefix: string): string {
  return `${prefix}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
}

/** 根据任务明细重算团队整体状态 */
function computeTeamStatus(tasks: TeamTaskDoc[], prev: TeamRunDoc["status"]): TeamRunDoc["status"] {
  if (tasks.length === 0) return "draft";
  if (tasks.some((t) => t.status === "running")) return "running";
  if (tasks.every((t) => t.status === "pending")) return prev === "draft" ? "draft" : "cancelled";
  const doneCnt = tasks.filter((t) => t.status === "done").length;
  const failCnt = tasks.filter((t) => t.status === "failed").length;
  const cancelCnt = tasks.filter((t) => t.status === "cancelled").length;
  if (doneCnt === tasks.length) return "done";
  if (failCnt > 0 && doneCnt === 0) return "failed";
  if (cancelCnt > 0 && doneCnt === 0 && failCnt === 0) return "cancelled";
  return "partial";
}

/** 为团队任务挑选默认引擎（轮询已安装的本机 AI CLI，无已安装 CLI 时回落内置 AI 接口） */
function pickEngine(clis: AiCliStatus[], idx: number): { id: string; name: string } {
  const ready = clis.filter((c) => c.found);
  if (ready.length > 0) {
    const c = ready[idx % ready.length];
    return { id: c.id, name: c.name };
  }
  return { id: "builtin-api", name: "内置 AI 接口" };
}

let persistTimer: ReturnType<typeof setTimeout> | null = null;
/** 串行接力/并行等待模式下的完成回调表：`${teamId}:${taskId}` -> resolve */
const taskWaiters = new Map<string, () => void>();
const seqCancelTeams = new Set<string>();
/** 日志帧合并缓冲（避免并行 CLI 刷屏导致 O(N²) 字符串复制与逐行重渲染） */
const MAX_TASK_OUT_CHARS = 64_000;
let pendingLogChunks: { team_id: string; task_id: string; line: string; stderr: boolean; delta?: boolean }[] = [];
let logFlushRaf: number | null = null;

function emitRunningCount(liveRunIds: Record<string, number>) {
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent("emd-team-running", { detail: Object.keys(liveRunIds).length }));
}

export interface AgentTeamPlanInput {
  title?: string;
  goal: string;
  mode?: "parallel" | "sequential";
  tasks: { role: string; cli_id?: string; prompt: string }[];
}

/**
 * 多 Agent 团队调度状态库（对标 T3 Code 多 CLI 编排）。
 * 仅由 TeamPanel 懒加载引入，不占首屏包体。
 */
export const useTeamStore = defineStore("team", {
  state: () => ({
    runs: [] as TeamRunDoc[],
    activeId: "" as string,
    clis: [] as AiCliStatus[],
    /** 正在运行中的成员：taskId -> run_id */
    liveRunIds: {} as Record<string, number>,
    /** 内联确认门待确认的团队 id */
    pendingConfirmTeamId: "" as string,
    /** 是否处于编辑/创建草稿视图 */
    editing: false,
    loaded: false,
    eventsReady: null as Promise<void> | null,
    generation: 0,
  }),
  getters: {
    modelEngines() {
      const settings = useSettingsStore().data;
      const engines = [{ id: "builtin-api", name: "当前 AI 接口" }];
      if (settings.local_llm_model) {
        engines.push({ id: "builtin-local", name: "本地 · " + settings.local_llm_model });
      }
      for (const profile of settings.ai_profiles ?? []) {
        if (!profile.api_key || !profile.id) continue;
        const models = new Set([profile.model, ...(profile.models ?? [])]);
        for (const model of models) {
          if (!model) continue;
          engines.push({
            id: "profile:" + JSON.stringify([profile.id, model]),
            name: profile.name + " · " + model,
          });
        }
      }
      return engines;
    },
    active(s): TeamRunDoc | null {
      return s.runs.find((r) => r.id === s.activeId) ?? s.runs[0] ?? null;
    },
    isAnyRunning(s): boolean {
      return Object.keys(s.liveRunIds).length > 0;
    },
    activeStats(): {
      total: number;
      done: number;
      running: number;
      failed: number;
      pending: number;
      cancelled: number;
      ratio: number;
      totalMs: number;
    } {
      const t = this.active?.tasks ?? [];
      const total = t.length;
      const done = t.filter((x) => x.status === "done").length;
      const running = t.filter((x) => x.status === "running").length;
      const failed = t.filter((x) => x.status === "failed").length;
      const cancelled = t.filter((x) => x.status === "cancelled").length;
      const pending = t.filter((x) => x.status === "pending").length;
      const finished = done + failed + cancelled;
      const totalMs = t.reduce((acc, x) => acc + (x.duration_ms ?? 0), 0);
      return {
        total,
        done,
        running,
        failed,
        pending,
        cancelled,
        ratio: total > 0 ? finished / total : 0,
        totalMs,
      };
    },
  },
  actions: {
    async init(force = false) {
      const generation = this.generation;
      await this.bindEvents();
      if (generation !== this.generation || (this.loaded && !force)) return;
      const [runs, clis] = await Promise.all([
        api.teamRunsList().catch(() => [] as TeamRunDoc[]),
        api.aiCliDetect().catch(() => [] as AiCliStatus[]),
      ]);
      if (generation !== this.generation) return;
      // 上次异常退出残留的 running 状态在重载后修正为 cancelled
      for (const r of runs) {
        let fixed = false;
        for (const t of r.tasks) {
          if (t.status === "running") {
            t.status = "cancelled";
            t.error = t.error || "上次会话已结束";
            fixed = true;
          }
        }
        if (fixed) r.status = computeTeamStatus(r.tasks, r.status);
      }
      this.runs = runs;
      this.clis = clis;
      if (!this.activeId || !this.runs.some((r) => r.id === this.activeId)) {
        this.activeId = this.runs[0]?.id ?? "";
      }
      if (this.runs.length === 0) {
        this.createDraft();
      } else {
        this.editing = this.active?.status === "draft";
      }
      this.loaded = true;
    },

    _flushPendingLogs() {
      logFlushRaf = null;
      if (!pendingLogChunks.length) return;
      const chunks = pendingLogChunks;
      pendingLogChunks = [];
      const grouped = new Map<string, { teamId: string; taskId: string; delta: boolean; parts: string[] }>();
      for (const ev of chunks) {
        const key = `${ev.team_id}:${ev.task_id}`;
        let g = grouped.get(key);
        if (!g) {
          g = { teamId: ev.team_id, taskId: ev.task_id, delta: !!ev.delta, parts: [] };
          grouped.set(key, g);
        }
        const text = ev.stderr
          ? ev.line
              .split("\n")
              .map((l) => (l ? `[stderr] ${l}` : l))
              .join("\n")
          : ev.line;
        g.parts.push(text);
      }
      for (const g of grouped.values()) {
        const team = this.runs.find((r) => r.id === g.teamId);
        const task = team?.tasks.find((t) => t.id === g.taskId);
        if (!task) continue;
        const added = g.parts.join(g.delta ? "" : "\n");
        let next = g.delta ? task.output + added : task.output ? `${task.output}\n${added}` : added;
        if (next.length > MAX_TASK_OUT_CHARS) {
          next = "…（前段日志过长已裁剪）\n" + next.slice(-MAX_TASK_OUT_CHARS);
        }
        task.output = next;
      }
    },

    _scheduleLogFlush() {
      if (logFlushRaf !== null) return;
      if (typeof requestAnimationFrame === "function" && !document.hidden) {
        logFlushRaf = requestAnimationFrame(() => this._flushPendingLogs());
      } else {
        logFlushRaf = window.setTimeout(() => this._flushPendingLogs(), 32);
      }
    },

    bindEvents(): Promise<void> {
      if (this.eventsReady) return this.eventsReady;
      const logs = api.onTeamTaskLog((ev) => {
        if (ev.team_id.startsWith("chat:")) return;
        pendingLogChunks.push(ev);
        this._scheduleLogFlush();
      });
      const completion = api.onTeamTaskDone((ev) => {
        if (ev.team_id.startsWith("chat:")) return;
        this._flushPendingLogs();
        if (this.liveRunIds[ev.task_id] === ev.run_id) {
          delete this.liveRunIds[ev.task_id];
          emitRunningCount(this.liveRunIds);
        }
        const team = this.runs.find((r) => r.id === ev.team_id);
        const task = team?.tasks.find((t) => t.id === ev.task_id);
        if (team && task) {
          task.duration_ms = ev.duration_ms;
          task.exit_code = ev.exit_code;
          task.error = ev.error;
          if (ev.ok) {
            task.status = "done";
          } else if (ev.error === "已取消" || ev.error === "已中止") {
            task.status = "cancelled";
          } else {
            task.status = "failed";
          }
          team.updated = stampNow();
          team.status = computeTeamStatus(team.tasks, team.status);
          this.schedulePersist();
        }
        const key = `${ev.team_id}:${ev.task_id}`;
        const wake = taskWaiters.get(key);
        if (wake) {
          taskWaiters.delete(key);
          wake();
        }
      });
      this.eventsReady = Promise.all([logs, completion]).then(() => undefined).catch(async error => {
        const registered = await Promise.allSettled([logs, completion]);
        for (const listener of registered) {
          if (listener.status === "fulfilled") listener.value();
        }
        this.eventsReady = null;
        throw error;
      });
      return this.eventsReady;
    },

    async refreshClis() {
      try {
        this.clis = await api.aiCliDetect();
      } catch {
        this.clis = [];
      }
    },

    cliNameOf(cliId: string): string {
      const model = this.modelEngines.find(engine => engine.id === cliId);
      if (model) return model.name;
      return this.clis.find((c) => c.id === cliId)?.name ?? cliId;
    },

    selectTeam(id: string) {
      if (!this.runs.some((r) => r.id === id)) return;
      this.activeId = id;
      this.pendingConfirmTeamId = "";
      this.editing = this.active?.status === "draft";
    },

    createDraft(goal = "") {
      const now = stampNow();
      const e0 = pickEngine(this.clis, 0);
      const e1 = pickEngine(this.clis, 1);
      const team: TeamRunDoc = {
        id: makeId("team"),
        title: `协作团队 ${this.runs.length + 1}`,
        goal,
        mode: "parallel",
        created: now,
        updated: now,
        status: "draft",
        tasks: [
          {
            id: makeId("task"),
            role: "架构与实现",
            cli_id: e0.id,
            cli_name: e0.name,
            prompt: goal || "分析目标需求并给出核心改动实现方案。",
            status: "pending",
            command_preview: "",
            duration_ms: null,
            exit_code: null,
            output: "",
            error: "",
          },
          {
            id: makeId("task"),
            role: "测试与审查",
            cli_id: e1.id,
            cli_name: e1.name,
            prompt: goal ? `针对「${goal}」检查边界条件、潜在风险并补充验证用例。` : "审查代码风险并补充关键测试用例。",
            status: "pending",
            command_preview: "",
            duration_ms: null,
            exit_code: null,
            output: "",
            error: "",
          },
        ],
      };
      this.runs.unshift(team);
      this.activeId = team.id;
      this.pendingConfirmTeamId = "";
      this.editing = true;
      this.schedulePersist();
      return team;
    },

    applyTemplate(kind: "arch-dev-review" | "dev-test-doc" | "dual-review") {
      const team = this.active;
      if (!team) return;
      const g = team.goal.trim() || "当前项目任务";
      const specs =
        kind === "arch-dev-review"
          ? [
              { role: "架构梳理", prompt: `梳理与「${g}」相关的模块边界、关键文件与接口设计，列出改动清单。` },
              { role: "核心开发", prompt: `围绕「${g}」完成核心逻辑实现与关键代码修改，并说明变更点。` },
              { role: "代码审查", prompt: `审查「${g}」的改动风险、边界条件、性能与安全隐患，给出修复建议。` },
            ]
          : kind === "dev-test-doc"
            ? [
                { role: "功能实现", prompt: `实现「${g}」的核心功能代码并保持与现有架构一致。` },
                { role: "测试验证", prompt: `为「${g}」编写单元测试与异常边界验证方案。` },
                { role: "文档更新", prompt: `为「${g}」整理简洁的使用说明与变更记录（Markdown）。` },
              ]
            : [
                { role: "主视角分析", prompt: `从正确性与可维护性视角，完整分析并给出「${g}」的实现方案。` },
                { role: "红队交叉评审", prompt: `从并发、边界、性能、兼容性视角对「${g}」做严格挑刺与替代方案对比。` },
              ];

      team.mode = kind === "arch-dev-review" ? "sequential" : "parallel";
      team.title = g.length > 16 ? g.slice(0, 16) + "…" : g;
      team.tasks = specs.map((sp, i) => {
        const eng = pickEngine(this.clis, i);
        return {
          id: makeId("task"),
          role: sp.role,
          cli_id: eng.id,
          cli_name: eng.name,
          prompt: sp.prompt,
          status: "pending",
          command_preview: "",
          duration_ms: null,
          exit_code: null,
          output: "",
          error: "",
        };
      });
      team.updated = stampNow();
      this.schedulePersist();
    },

    /** 利用内置 AI 按总目标自动拆解 2–4 个团队成员子任务 */
    async aiPlanTasks(goal: string): Promise<{ ok: boolean; msg: string }> {
      const team = this.active;
      const clean = goal.trim();
      if (!team || !clean) return { ok: false, msg: "请先输入团队总目标" };
      const sys =
        '你是多 Agent 团队调度器。把用户的研发目标拆解为 2 到 4 个独立清晰的子任务。只输出 JSON 数组，格式为 [{"role":"角色名","prompt":"具体可执行的子任务指令"}]，不要输出其他解释或 Markdown 围栏。';
      try {
        const raw = await api.aiChat(`总目标：${clean}`, sys);
        const match = raw.match(/\[[\s\S]*\]/);
        if (!match) throw new Error("AI 返回格式不是 JSON 数组");
        const parsed = JSON.parse(match[0]) as { role?: string; prompt?: string }[];
        const valid = parsed.filter((x) => x && typeof x.role === "string" && typeof x.prompt === "string");
        if (!valid.length) throw new Error("拆解结果为空");
        team.title = clean.length > 16 ? clean.slice(0, 16) + "…" : clean;
        team.tasks = valid.slice(0, 5).map((item, i) => {
          const eng = pickEngine(this.clis, i);
          return {
            id: makeId("task"),
            role: item.role!.trim() || `成员 ${i + 1}`,
            cli_id: eng.id,
            cli_name: eng.name,
            prompt: item.prompt!.trim(),
            status: "pending",
            command_preview: "",
            duration_ms: null,
            exit_code: null,
            output: "",
            error: "",
          };
        });
        team.updated = stampNow();
        this.schedulePersist();
        return { ok: true, msg: `已自动拆解 ${team.tasks.length} 个子任务` };
      } catch (e) {
        return { ok: false, msg: `自动拆解失败：${String(e)}` };
      }
    },

    addMember() {
      const team = this.active;
      if (!team) return;
      const eng = pickEngine(this.clis, team.tasks.length);
      team.tasks.push({
        id: makeId("task"),
        role: `成员 ${team.tasks.length + 1}`,
        cli_id: eng.id,
        cli_name: eng.name,
        prompt: "",
        status: "pending",
        command_preview: "",
        duration_ms: null,
        exit_code: null,
        output: "",
        error: "",
      });
      this.schedulePersist();
    },

    removeMember(taskId: string) {
      const team = this.active;
      if (!team) return;
      team.tasks = team.tasks.filter((t) => t.id !== taskId);
      this.schedulePersist();
    },

    setMemberCli(task: TeamTaskDoc, cliId: string) {
      this.pendingConfirmTeamId = "";
      task.command_preview = "";
      task.cli_id = cliId;
      task.cli_name = this.cliNameOf(cliId);
      this.schedulePersist();
    },

    /** 打开内联确认门：拉取每个成员的实际调度命令预览 */
    async requestLaunch(teamId: string): Promise<{ ok: boolean; msg: string }> {
      const team = this.runs.find((r) => r.id === teamId);
      if (!team) return { ok: false, msg: "未找到团队" };
      const valid = team.tasks.filter((t) => t.prompt.trim().length > 0);
      if (!valid.length) return { ok: false, msg: "请至少为一个成员填写子任务提示词" };
      team.tasks = valid;
      if (team.goal.trim() && team.title.startsWith("协作团队")) {
        const g = team.goal.trim();
        team.title = g.length > 16 ? g.slice(0, 16) + "…" : g;
      }
      for (const task of team.tasks) {
        task.cli_name = this.cliNameOf(task.cli_id);
        try {
          task.command_preview = await api.teamPreviewCommand(task.cli_id);
        } catch (e) {
          task.command_preview = `不可用：${String(e)}`;
        }
      }
      this.pendingConfirmTeamId = team.id;
      return { ok: true, msg: "" };
    },

    cancelConfirm() {
      this.pendingConfirmTeamId = "";
    },

    /** 兼容 AI 对话自动创建多 Agent 团队：解析并校准本机可用 CLI + 预生成命令预览 */
    async createFromAgentPlan(plan: AgentTeamPlanInput): Promise<TeamRunDoc> {
      await this.init();
      if (this.clis.length === 0) {
        await this.refreshClis();
      }
      const now = stampNow();
      const goal = (plan.goal || "").trim();
      const rawTitle = (plan.title || goal || `协作团队 ${this.runs.length + 1}`).trim();
      const title = rawTitle.length > 22 ? rawTitle.slice(0, 22) + "…" : rawTitle;
      const mode: "parallel" | "sequential" = plan.mode === "sequential" ? "sequential" : "parallel";

      const resolveEngine = (hint: string | undefined, idx: number): { id: string; name: string } => {
        const clean = (hint || "").trim().toLowerCase();
        if (clean === "builtin-api" || clean === "builtin" || clean === "api") {
          return { id: "builtin-api", name: "内置 AI 接口" };
        }
        if (clean) {
          const profile = this.modelEngines.find(e => e.id === hint || e.name.toLowerCase() === clean);
          if (profile) return profile;
          const hit = this.clis.find(
            (c) =>
              c.found &&
              (c.id.toLowerCase() === clean ||
                c.command.toLowerCase() === clean ||
                c.name.toLowerCase().includes(clean)),
          );
          if (hit) return { id: hit.id, name: hit.name };
        }
        return pickEngine(this.clis, idx);
      };

      const rawTasks = (plan.tasks ?? [])
        .filter((x) => x && typeof x.prompt === "string" && x.prompt.trim().length > 0)
        .slice(0, 6);
      const specs =
        rawTasks.length > 0
          ? rawTasks
          : [
              { role: "主分析与实现", prompt: goal || "分析当前项目需求并给出核心实现方案。" },
              { role: "审查与验证", prompt: goal ? `针对「${goal}」做边界风险检查与验证建议。` : "检查改动风险并给出验证建议。" },
            ];

      const tasks: TeamTaskDoc[] = specs.map((sp, i) => {
        const eng = resolveEngine(sp.cli_id, i);
        return {
          id: makeId("task"),
          role: (sp.role || "").trim() || `成员 ${i + 1}`,
          cli_id: eng.id,
          cli_name: eng.name,
          prompt: sp.prompt.trim(),
          status: "pending",
          command_preview: "",
          duration_ms: null,
          exit_code: null,
          output: "",
          error: "",
        };
      });

      await Promise.all(
        tasks.map(async (task) => {
          try {
            task.command_preview = await api.teamPreviewCommand(task.cli_id);
          } catch (e) {
            task.command_preview = `不可用：${String(e)}`;
          }
        }),
      );

      const team: TeamRunDoc = {
        id: makeId("team"),
        title,
        goal: goal || title,
        mode,
        created: now,
        updated: now,
        status: "draft",
        tasks,
      };
      this.runs.unshift(team);
      this.activeId = team.id;
      this.pendingConfirmTeamId = "";
      this.editing = true;
      this.schedulePersist();
      return team;
    },

    /** 刷新指定团队各成员的命令预览（在对话内联切换 CLI 后即时同步） */
    async refreshTeamPreviews(teamId: string) {
      const team = this.runs.find((r) => r.id === teamId);
      if (!team) return;
      await Promise.all(
        team.tasks.map(async (task) => {
          task.cli_name = this.cliNameOf(task.cli_id);
          try {
            task.command_preview = await api.teamPreviewCommand(task.cli_id);
          } catch (e) {
            task.command_preview = `不可用：${String(e)}`;
          }
        }),
      );
    },

    /** 经用户内联确认后正式启动团队（并行或串行接力），并等待所有目标成员执行完毕 */
    async confirmLaunch(teamId: string, onlyFailed = false) {
      const team = this.runs.find((r) => r.id === teamId);
      if (!team) return;
      this.pendingConfirmTeamId = "";
      this.editing = false;
      seqCancelTeams.delete(team.id);

      const generation = this.generation;
      const targets = onlyFailed
        ? team.tasks.filter((t) => t.status === "failed" || t.status === "cancelled" || t.status === "pending")
        : team.tasks;
      if (!targets.length) return;

      for (const t of targets) {
        t.status = "pending";
        t.output = "";
        t.error = "";
        t.exit_code = null;
        t.duration_ms = null;
      }
      team.status = "running";
      team.updated = stampNow();
      this.schedulePersist();

      if (team.mode === "parallel") {
        await Promise.all(targets.map((t) => this.launchSingleTaskAndWait(team, t, null)));
      } else {
        // 串行接力：依次执行，并自动把前序完成产出压缩后注入下一步上下文
        const summaries: string[] = [];
        for (const t of team.tasks) {
          if (generation !== this.generation || seqCancelTeams.has(team.id)) break;
          if (!targets.includes(t)) {
            if (t.status === "done" && t.output.trim()) {
              summaries.push(`- [${t.role}]：${t.output.trim().slice(-1200)}`);
            }
            continue;
          }
          const ctx = summaries.length ? summaries.join("\n\n") : null;
          await this.launchSingleTaskAndWait(team, t, ctx);
          if (t.status === "done" && t.output.trim()) {
            summaries.push(`- [${t.role}]：${t.output.trim().slice(-1200)}`);
          }
        }
      }
      if (generation !== this.generation) return;
      this._flushPendingLogs();
      team.status = computeTeamStatus(team.tasks, team.status);
      this.schedulePersist();
    },

    async launchSingleTask(team: TeamRunDoc, task: TeamTaskDoc, ctx: string | null) {
      task.status = "running";
      task.error = "";
      task.output = "";
      task.exit_code = null;
      task.duration_ms = null;
      team.status = "running";
      try {
        await this.bindEvents();
        if (!this.runs.includes(team) || task.status !== "running") return;
        const res = await api.teamRunWorker({
          teamId: team.id,
          taskId: task.id,
          cliId: task.cli_id,
          expectedCommand: task.command_preview || undefined,
          expectedRoot: useVaultStore().root,
          prompt: task.prompt,
          role: task.role,
          contextSummary: ctx,
        });
        task.command_preview = res.command;
        if (!this.runs.includes(team) || task.status !== "running") {
          void api.teamKillWorker(res.run_id);
          return;
        }
        this.liveRunIds[task.id] = res.run_id;
        emitRunningCount(this.liveRunIds);
      } catch (e) {
        task.status = "failed";
        task.error = String(e);
        task.output = String(e);
        team.status = computeTeamStatus(team.tasks, team.status);
        this.schedulePersist();
      }
    },

    async launchSingleTaskAndWait(team: TeamRunDoc, task: TeamTaskDoc, ctx: string | null) {
      const key = `${team.id}:${task.id}`;
      const donePromise = new Promise<void>((resolve) => {
        taskWaiters.set(key, resolve);
      });
      await this.launchSingleTask(team, task, ctx);
      if (task.status !== "running") {
        taskWaiters.delete(key);
        return;
      }
      await donePromise;
    },

    async retryTask(teamId: string, taskId: string) {
      const team = this.runs.find((r) => r.id === teamId);
      const task = team?.tasks.find((t) => t.id === taskId);
      if (!team || !task || task.status === "running") return;
      await this.launchSingleTask(team, task, null);
    },

    async stopTask(teamId: string, taskId: string) {
      const runId = this.liveRunIds[taskId];
      if (runId !== undefined) {
        delete this.liveRunIds[taskId];
        emitRunningCount(this.liveRunIds);
        await api.teamKillWorker(runId).catch(() => undefined);
      }
      const team = this.runs.find((r) => r.id === teamId);
      const task = team?.tasks.find((t) => t.id === taskId);
      if (team && task && task.status === "running") {
        task.status = "cancelled";
        task.error = "已手动停止";
        team.status = computeTeamStatus(team.tasks, team.status);
        this.schedulePersist();
      }
      const wake = taskWaiters.get(`${teamId}:${taskId}`);
      if (wake) {
        taskWaiters.delete(`${teamId}:${taskId}`);
        wake();
      }
    },

    async stopTeam(teamId: string) {
      seqCancelTeams.add(teamId);
      const team = this.runs.find((r) => r.id === teamId);
      if (!team) return;
      for (const t of team.tasks) {
        if (t.status === "running") {
          await this.stopTask(teamId, t.id);
        } else if (t.status === "pending") {
          t.status = "cancelled";
          t.error = "团队已中止";
        }
      }
      team.status = computeTeamStatus(team.tasks, team.status);
      this.schedulePersist();
    },

    async deleteTeam(teamId: string) {
      await this.stopTeam(teamId);
      this.runs = this.runs.filter((r) => r.id !== teamId);
      if (this.activeId === teamId) {
        this.activeId = this.runs[0]?.id ?? "";
      }
      if (this.runs.length === 0) {
        this.createDraft();
      } else {
        this.editing = this.active?.status === "draft";
        this.schedulePersist();
      }
    },

    /** 为 AI Agent 工具观察生成紧凑结构化回报（带 [team_id:...] 锚点便于会话持久化回显卡片） */
    buildAgentObservation(teamId: string): string {
      const team = this.runs.find((r) => r.id === teamId);
      if (!team) return `[team_id:${teamId}] 未找到团队记录`;
      const doneCnt = team.tasks.filter((t) => t.status === "done").length;
      const lines: string[] = [
        `[team_id:${team.id}] 多 Agent 团队「${team.title}」执行状态：${team.status}（完成 ${doneCnt}/${team.tasks.length}，模式：${team.mode === "parallel" ? "并行" : "串行"}）`,
        "",
      ];
      for (const [i, t] of team.tasks.entries()) {
        const sec = t.duration_ms != null ? ` · ${(t.duration_ms / 1000).toFixed(1)}s` : "";
        const err = t.error ? ` · ${t.error}` : "";
        lines.push(`## ${i + 1}. ${t.role}（${t.cli_name} · ${t.status}${sec}${err}）`);
        const out = t.output.trim();
        lines.push(out ? (out.length > 1800 ? "…\n" + out.slice(-1800) : out) : "（无输出）");
        lines.push("");
      }
      return lines.join("\n");
    },

    /** 将整个团队成员的执行结果组装为结构化报告，供复制或交由主 AI 对话最终归纳 */
    buildSummaryPrompt(teamId: string): string {
      const team = this.runs.find((r) => r.id === teamId);
      if (!team) return "";
      const lines: string[] = [
        `以下是多 Agent 团队「${team.title}」的执行汇报（目标：${team.goal || "未填写"}）：`,
        "",
      ];
      for (const [i, t] of team.tasks.entries()) {
        const stLabel =
          t.status === "done"
            ? "已完成"
            : t.status === "failed"
              ? `失败(${t.error})`
              : t.status === "cancelled"
                ? "已取消"
                : t.status;
        const sec = t.duration_ms != null ? ` · ${(t.duration_ms / 1000).toFixed(1)}s` : "";
        lines.push(`### ${i + 1}. ${t.role}（${t.cli_name} · ${stLabel}${sec}）`);
        lines.push(t.output.trim() ? t.output.trim().slice(-2500) : "（无输出）");
        lines.push("");
      }
      lines.push("请综合以上各成员的执行结果，提炼最终结论、待确认风险以及下一步建议。");
      return lines.join("\n");
    },

    schedulePersist() {
      if (persistTimer) clearTimeout(persistTimer);
      persistTimer = setTimeout(() => {
        persistTimer = null;
        void api.teamRunsSave(this.runs).catch(() => undefined);
      }, 300);
    },

    reset() {
      this.generation++;
      if (persistTimer) {
        clearTimeout(persistTimer);
        persistTimer = null;
      }
      if (logFlushRaf !== null) {
        if (typeof cancelAnimationFrame === "function") cancelAnimationFrame(logFlushRaf);
        clearTimeout(logFlushRaf);
        logFlushRaf = null;
      }
      pendingLogChunks = [];
      for (const runId of Object.values(this.liveRunIds)) {
        void api.teamKillWorker(runId).catch(() => undefined);
      }
      this.liveRunIds = {};
      emitRunningCount(this.liveRunIds);
      this.runs = [];
      this.activeId = "";
      this.pendingConfirmTeamId = "";
      this.editing = false;
      this.loaded = false;
      for (const wake of taskWaiters.values()) wake();
      taskWaiters.clear();
      seqCancelTeams.clear();
    },
  },
});
