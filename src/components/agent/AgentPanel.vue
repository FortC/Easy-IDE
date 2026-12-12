<template>
  <div class="ag-panel">
    <!-- 模式切换：单 Agent 对话 / 多 Agent 团队调度（同处右侧 AI 面板，遵守单一入口规则） -->
    <div class="ag-mode-bar">
      <button
        class="ag-mode-btn"
        :class="{ 'is-active': panelMode === 'chat' }"
        @click="panelMode = 'chat'"
      >
        <Icon name="zap" :size="12" />
        <span>对话</span>
      </button>
      <button
        class="ag-mode-btn"
        :class="{ 'is-active': panelMode === 'team' }"
        title="调度多个本机 AI CLI / 接口协作完成任务，并实时跟踪每个成员进度"
        @click="panelMode = 'team'"
      >
        <Icon name="layers" :size="12" />
        <span>团队</span>
        <span v-if="teamRunningCount > 0" class="ag-mode-badge">{{ teamRunningCount }}</span>
      </button>
    </div>

    <TeamPanel v-if="panelMode === 'team'" @summarize="onTeamSummarize" />

    <template v-else>
    <!-- 头部：会话管理 + 快速切换 OA 模型 / CLI 入口 -->
    <div class="ag-head">
      <select
        class="ag-session-select"
        :value="agent.sessionId"
        @change="onSessionChange"
      >
        <option value="" disabled>{{ t("ag.pickSession") }}</option>
        <option v-for="s in agent.sessions" :key="s.id" :value="s.id">
          {{ s.title || s.id }} · {{ shortTime(s.updated) }}
        </option>
      </select>
      <button
        ref="quickBtn"
        :disabled="agent.streaming"
        class="ag-engine-btn"
        :class="{ 'is-open': quickOpen }"
        title="切换模型、接口档案（含 CC Switch 导入）或启动本机 AI CLI"
        @click="quickOpen = !quickOpen"
      >
        <span class="ag-engine-dot" :class="{ 'is-ready': engineConfigured }" />
        <span class="ag-engine-txt">{{ activeEngineLabel }}</span>
        <Icon name="chevron-down" :size="10" />
      </button>
      <button class="ag-tool-btn" :title="t('ag.newSession')" @click="agent.newSession()">
        <Icon name="plus" :size="13" />
      </button>
      <button
        v-if="agent.sessionId"
        class="ag-tool-btn"
        :title="t('ag.delSession')"
        @click="agent.deleteSession(agent.sessionId)"
      >
        <Icon name="trash-2" :size="13" />
      </button>
    </div>
    <AiQuickMenu v-if="quickOpen" :anchor="quickBtn" @close="quickOpen = false" />

    <!-- 消息流 -->
    <div ref="listEl" class="ag-list" @click="onListClick">
      <div v-if="agent.items.length === 0" class="ag-placeholder">
        <div class="ag-ph-title">{{ t("ag.ph") }}</div>
        <div class="ag-ph-tips">
          <span><code>/</code> 调用本机与项目技能</span>
          <span><code>@</code> 引用代码或笔记 (.md)</span>
          <span>左侧树 / 笔记右键或拖拽加入对话</span>
          <span v-if="agent.localEngine?.acp">ACP 文本对话，代理权限请求会自动拒绝</span>
          <span v-else-if="agent.localEngine">确认后将文字与近期对话发送给本机 CLI</span>
          <span v-else><code>Ctrl+V</code> 直接粘贴截图识图</span>
        </div>
      </div>
      <template v-for="(it, i) in agent.items" :key="i">
        <div
          v-if="it.role === 'user' && !it.content.startsWith('[工具结果]\n')"
          class="ag-msg ag-msg-user"
        >
          <div class="ag-bubble ag-bubble-user">
            <div v-if="it.badges?.length" class="ag-u-badges">
              <span
                v-for="(b, bi) in it.badges"
                :key="bi"
                class="ag-u-badge"
                :class="b.kind === 'skill' ? 'is-skill' : ''"
                :title="b.sub || b.label"
              >
                {{ b.label }}
              </span>
            </div>
            <div v-if="it.images?.length" class="ag-u-imgs">
              <img
                v-for="(img, ii) in it.images"
                :key="ii"
                class="ag-u-img"
                :src="`data:${img.mime};base64,${img.data}`"
                :alt="img.name"
                :title="`${img.name}（点击放大预览）`"
                @click="previewImg = `data:${img.mime};base64,${img.data}`"
              />
            </div>
            <div v-if="it.display !== undefined ? it.display : it.content">
              {{ it.display !== undefined ? it.display : it.content }}
            </div>
          </div>
        </div>
        <div v-else-if="it.role === 'assistant'" class="ag-msg ag-msg-ai">
          <!-- 已完成消息的思考过程折叠块 -->
          <div v-if="it.thinking" class="ag-think-card">
            <button class="ag-think-head" @click="toggleThink(i)">
              <Icon :name="openThinks.has(i) ? 'chevron-down' : 'chevron-right'" :size="11" />
              <span>思考过程（{{ it.thinking.length }} 字）</span>
            </button>
            <div v-if="openThinks.has(i)" class="ag-think-body">{{ it.thinking }}</div>
          </div>
          <!-- 多 Agent 团队工具调用：直接内联渲染可交互实时进度/历史卡片 -->
          <InlineTeamCard
            v-if="it.tool && it.tool.name === 'create_team' && teamIdOf(it.tool)"
            :team-id="teamIdOf(it.tool)"
            mode="live"
            @open-team="openTeamPanel"
            @summarize="onTeamSummarize"
          />
          <!-- 其他工具调用块：语义化图标 + 步骤序号 + 状态标识（AI6） -->
          <div v-else-if="it.tool" class="ag-tool" :class="{ 'is-rejected': it.tool.rejected }">
            <button class="ag-tool-head" @click="toggleTool(i)">
              <span class="ag-tool-step">{{ toolStep(i) }}</span>
              <Icon :name="toolIcon(it.tool.name)" :size="12" />
              <span class="ag-tool-name">{{ toolLabel(it.tool.name) }}</span>
              <span class="ag-tool-args">{{ toolSummary(it.tool) }}</span>
              <span class="ag-tool-status" :class="'is-' + (it.tool.rejected ? 'rejected' : 'ok')">
                {{ it.tool.rejected ? t("ag.toolRejected") : t("ag.toolDone") }}
              </span>
              <Icon :name="openTools.has(i) ? 'chevron-down' : 'chevron-right'" :size="12" />
            </button>
            <div v-if="openTools.has(i)" class="ag-tool-body">
              <pre class="ag-pre">{{ it.tool.result }}</pre>
              <!-- B5.2：AI 执行过命令 → 可存成代码区头部的按钮，点击直接执行不再问AI -->
              <div v-if="saveableOf(it.tool)" class="ag-tool-save">
                <button
                  class="ag-save-btn"
                  :class="{ 'is-done': savedIds.has(saveKeyOf(it.tool)) }"
                  :title="t('sa.saveAsTip')"
                  @click="saveAsButton(it.tool)"
                >
                  <Icon name="zap" :size="12" />
                  <span>{{ savedIds.has(saveKeyOf(it.tool)) ? t("sa.saved") : t("sa.saveAs") }}</span>
                </button>
              </div>
            </div>
          </div>
          <div
            v-if="plainBodyOf(it.content)"
            class="ag-bubble ag-bubble-ai md-body"
            v-html="renderCached(plainBodyOf(it.content))"
          />
        </div>
      </template>

      <!-- 流式输出中 -->
      <div v-if="agent.streaming" class="ag-msg ag-msg-ai ag-msg-stream">
        <!-- 多 Agent 团队创建确认门（内联展示成员 CLI 与命令预览） -->
        <InlineTeamCard
          v-if="agent.pendingTeam"
          :team-id="agent.pendingTeam.teamId"
          :thought="agent.pendingTeam.thought"
          mode="confirm"
          @approve="agent.resolveTeam(true)"
          @deny="agent.resolveTeam(false)"
          @open-team="openTeamPanel"
        />
        <!-- 正在对话流内实时执行的多 Agent 团队 -->
        <InlineTeamCard
          v-else-if="agent.runningTeamId"
          :team-id="agent.runningTeamId"
          mode="live"
          :is-awaiting="true"
          @detach="agent.detachRunningTeam()"
          @open-team="openTeamPanel"
          @summarize="onTeamSummarize"
        />
        <!-- 文件修改提案 / 命令执行确认门（按需懒加载） -->
        <AgentConfirmGate v-else-if="agent.pendingEdit || agent.pendingCommand" />
        <template v-else>
          <!-- 推理模型实时思考流：首字即展示，正文开始输出后自动收起 -->
          <div v-if="agent.streamThinking" class="ag-think-card is-live">
            <button class="ag-think-head" @click="liveThinkOpen = !liveThinkOpen">
              <span v-if="!agent.streamText" class="ag-dots"><i /><i /><i /></span>
              <Icon v-else :name="liveThinkOpen ? 'chevron-down' : 'chevron-right'" :size="11" />
              <span>{{ agent.streamText ? `已完成思考（${agent.streamThinking.length} 字）` : `正在思考（${agent.streamThinking.length} 字）…` }}</span>
            </button>
            <div v-if="liveThinkOpen" ref="liveThinkEl" class="ag-think-body">{{ agent.streamThinking }}</div>
          </div>
          <div v-if="agent.streamText" class="ag-bubble ag-bubble-ai md-body" v-html="streamHtml" />
          <!-- 尚未收到任何思考或正文帧时展示三点脉冲 -->
          <div v-else-if="!agent.streamThinking" class="ag-thinking">
            <span class="ag-dots"><i /><i /><i /></span>
            <span>{{ thinkingLabel }}</span>
          </div>
        </template>
      </div>

      <div v-if="agent.hitLoopLimit && !agent.streaming" class="ag-continue-bar">
        <span>已达本轮步骤上限</span>
        <button class="emd-btn emd-btn-sm emd-btn-accent" @click="agent.run('请基于当前进展继续执行剩余步骤。')">
          继续执行
        </button>
      </div>

      <div v-if="agent.error" class="ag-error">{{ agent.error }}</div>
    </div>

    <!-- 图片点击放大预览 -->
    <div v-if="previewImg" class="ag-img-modal" @click="previewImg = ''">
      <img :src="previewImg" alt="preview" @click.stop />
    </div>

    <!-- Harness 输入区（按需异步加载，保持零首屏包体膨胀） -->
    <AgentComposer @open-engine="quickOpen = true" />
    </template>
  </div>
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import Icon from "../common/Icon.vue";

const AgentConfirmGate = defineAsyncComponent(() => import("./AgentConfirmGate.vue"));
const AiQuickMenu = defineAsyncComponent(() => import("./AiQuickMenu.vue"));
const TeamPanel = defineAsyncComponent(() => import("./TeamPanel.vue"));
const InlineTeamCard = defineAsyncComponent(() => import("./InlineTeamCard.vue"));
const AgentComposer = defineAsyncComponent(() => import("./AgentComposer.vue"));
import { useAgentStore } from "../../stores/agent";
import { useSettingsStore } from "../../stores/settings";
import { useUiStore } from "../../stores/ui";
import { useEditorStore } from "../../stores/editor";
import { t } from "../../i18n";

const agent = useAgentStore();
const settings = useSettingsStore();
const ui = useUiStore();
const editor = useEditorStore();
const panelMode = ref<"chat" | "team">("chat");
const teamRunningCount = ref(0);
const listEl = ref<HTMLElement>();
const quickBtn = ref<HTMLElement>();
const quickOpen = ref(false);
const openTools = ref(new Set<number>());
const openThinks = ref(new Set<number>());
const liveThinkOpen = ref(true);
const liveThinkEl = ref<HTMLElement>();
const previewImg = ref("");
/** 已存过按钮的命令（用于把「保存为按钮」按钮切成「已保存」态） */
const savedIds = ref(new Set<string>());

const thinkingLabel = computed(() => {
  const st = agent.activeStep;
  if (!st) return t("ag.thinking");
  if (st.tool === "compact") return "正在压缩上下文…";
  if (st.tool) return `第 ${st.step} 步 · ${toolLabel(st.tool)}…`;
  return st.step > 1 ? `第 ${st.step} 步 · 推理中…` : t("ag.thinking");
});

const engineConfigured = computed(
  () => !!agent.localEngine || settings.data.local_llm_enabled || !!settings.data.ai_api_key?.trim(),
);

const activeEngineLabel = computed(() => {
  if (agent.localEngine) return agent.localEngine.name + (agent.localEngine.acp ? " · ACP" : "");
  if (settings.data.local_llm_enabled) return settings.data.local_llm_model || "本地";
  const m = settings.data.ai_model || "";
  if (m) return m.length > 18 ? m.slice(0, 18) + "…" : m;
  return settings.data.ai_provider === "anthropic" ? "Claude" : "OpenAI";
});

function toggleThink(i: number) {
  const s = new Set(openThinks.value);
  if (s.has(i)) s.delete(i);
  else s.add(i);
  openThinks.value = s;
}

function onTeamSummarize(prompt: string) {
  panelMode.value = "chat";
  void agent.run(prompt);
}

function openTeamPanel(teamId: string) {
  void import("../../stores/team").then(({ useTeamStore }) => {
    const ts = useTeamStore();
    if (teamId) ts.selectTeam(teamId);
    panelMode.value = "team";
  });
}

function teamIdOf(tool: { args: Record<string, string>; result: string }): string {
  if (tool.args?._team_id) return tool.args._team_id;
  const m = /^\[team_id:([^\]]+)\]/.exec(tool.result || "");
  return m ? m[1] : "";
}

function onTeamRunningEv(ev: Event) {
  teamRunningCount.value = Number((ev as CustomEvent<number>).detail) || 0;
}

/** 代码块一键复制 / 直接插入当前编辑器光标处 */
function onListClick(ev: MouseEvent) {
  const btn = (ev.target as HTMLElement).closest<HTMLButtonElement>("[data-code-action]");
  if (!btn) return;
  const code = btn.closest(".md-code-block")?.querySelector("pre code")?.textContent ?? "";
  if (!code) return;
  const act = btn.dataset.codeAction;
  if (act === "copy") {
    void navigator.clipboard.writeText(code).then(() => {
      const old = btn.textContent;
      btn.textContent = "已复制";
      setTimeout(() => (btn.textContent = old || "复制"), 1200);
    });
  } else if (act === "insert") {
    if (!editor.isOpen) {
      ui.notify("请先打开一个文件再插入代码", "info");
      return;
    }
    window.dispatchEvent(new CustomEvent("emd-insert-text", { detail: code }));
    ui.notify("已插入到当前编辑器光标处", "success");
  } else if (act === "replace") {
    if (!editor.isOpen) {
      ui.notify("请先打开一个文件再替换代码", "info");
      return;
    }
    window.dispatchEvent(new CustomEvent("emd-replace-selection", { detail: code }));
    ui.notify("已应用到当前选区（可 Ctrl+Z 撤销）", "success");
  }
}

/** 只有 run_command 且带实际命令时才可存（B5.2） */
function saveableOf(tool: { name: string; args: Record<string, string> }) {
  if (tool.name !== "run_command") return false;
  const c = tool.args?.command;
  return !!c && c.trim().length > 0;
}
function saveKeyOf(tool: { args: Record<string, string> }): string {
  return (tool.args?.command ?? "").trim();
}

/** 保存为顶部快捷按钮（B5.2，逻辑按需懒载入） */
async function saveAsButton(tool: { args: Record<string, string> }) {
  const command = (tool.args?.command ?? "").trim();
  if (!command) return;
  const { saveToolCommandAsButton } = await import("../../lib/agentRunner");
  if (await saveToolCommandAsButton(command)) {
    savedIds.value = new Set(savedIds.value).add(command);
    ui.notify(t("sa.saved"));
  }
}

async function onSessionChange(e: Event) {
  const id = (e.target as HTMLSelectElement).value;
  if (id) await agent.loadSession(id);
}

function toggleTool(i: number) {
  const s = new Set(openTools.value);
  if (s.has(i)) s.delete(i);
  else s.add(i);
  openTools.value = s;
}

function toolSummary(tool: { name: string; args: Record<string, string> }): string {
  const a =
    tool.args.command ||
    tool.args.path ||
    tool.args.name ||
    (tool.args.skill ? `${tool.args.skill}/${tool.args.file ?? ""}` : "") ||
    tool.args.query ||
    "";
  return a.length > 40 ? a.slice(0, 40) + "…" : a;
}

/** 工具名 → 语义化图标（AI6：让调用过程一眼可辨类型） */
function toolIcon(name: string): string {
  switch (name) {
    case "read_file":
    case "read_skill_file":
      return "file-text";
    case "write_file":
    case "edit_file":
      return "file-code";
    case "list_dir":
      return "folder";
    case "find_files":
    case "search_text":
    case "search_symbols":
      return "search";
    case "load_skill":
      return "zap";
    case "run_command":
      return "terminal";
    case "create_team":
      return "layers";
    default:
      return "settings-2";
  }
}

/** 工具名 → 中文标签 */
function toolLabel(name: string): string {
  const map: Record<string, string> = {
    read_file: "读取文件",
    edit_file: "局部修改",
    write_file: "写入文件",
    list_dir: "浏览目录",
    find_files: "查找文件",
    search_text: "全文搜索",
    search_symbols: "符号搜索",
    load_skill: "加载技能",
    read_skill_file: "读取技能文档",
    run_command: "执行命令",
    create_team: "多 Agent 团队",
  };
  return map[name] ?? name;
}

/** 步骤序号：该条消息在本次会话的工具调用中的次序 */
function toolStep(i: number): number {
  let n = 0;
  for (let k = 0; k <= i && k < agent.items.length; k++) {
    if (agent.items[k].tool) n++;
  }
  return n;
}

/** 去掉工具 JSON 块后的正文（纯 JSON 工具调用则不显示气泡；带轻量缓存避免每次重渲染跑两遍正则） */
const plainBodyCache = new Map<string, string>();
function plainBodyOf(content: string): string {
  const hit = plainBodyCache.get(content);
  if (hit !== undefined) return hit;
  let out = content;
  const fence = /```(?:json)?\s*[\s\S]*?```/.exec(content);
  if (fence) {
    out = content.replace(fence[0], "").trim();
  } else if (content.trim().startsWith('{"tool"')) {
    out = "";
  }
  if (plainBodyCache.size >= 160) plainBodyCache.clear();
  plainBodyCache.set(content, out);
  return out;
}

// 性能：markdown-it 走懒加载 —— AI 消息渲染时才载入，首屏主包不含它。
// 使用非响应式 Map + rAF 合并的 cacheRev 计数器，消除大 Map 的 Vue Proxy 内存与追踪开销。
const htmlCache = new Map<string, string>();
const htmlCacheRev = ref(0);
let cacheBumpRaf = 0;

function bumpHtmlCache() {
  if (cacheBumpRaf) return;
  cacheBumpRaf = requestAnimationFrame(() => {
    cacheBumpRaf = 0;
    htmlCacheRev.value++;
  });
}

type MdModule = typeof import("../../lib/markdown/md-render");
const mdMod = ref<MdModule | null>(null);
let mdLoading: Promise<MdModule> | null = null;

/** 懒载入 markdown-it；失败返回 null，调用方回落纯文本 */
async function ensureMd(): Promise<MdModule | null> {
  if (mdMod.value) return mdMod.value;
  if (!mdLoading) {
    mdLoading = import("../../lib/markdown/md-render").then((m) => {
      mdMod.value = m;
      return m;
    });
  }
  try {
    return await mdLoading;
  } catch {
    return null;
  }
}

function escapePlain(s: string): string {
  return s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`).replace(/\n/g, "<br>");
}

/** 同步取渲染结果：命中缓存直接返回，否则先返回安全转义的纯文本并触发一次异步渲染（限制上限防长期会话内存泄漏） */
function renderCached(src: string): string {
  void htmlCacheRev.value;
  const hit = htmlCache.get(src);
  if (hit !== undefined) return hit;
  void ensureMd().then((m) => {
    if (!m || htmlCache.has(src)) return;
    try {
      if (htmlCache.size >= 140) {
        const oldest = htmlCache.keys().next().value;
        if (oldest !== undefined) htmlCache.delete(oldest);
      }
      htmlCache.set(src, m.renderMarkdown(src, { resolveNote: () => null, attachmentsDir: "assets" }));
      bumpHtmlCache();
    } catch {
      /* 渲染失败保留纯文本 */
    }
  });
  return escapePlain(src);
}

/** 预热：浏览器空闲时再异步拉取 markdown-it，避免阻塞首屏冷启动网络与解析 */
onMounted(() => {
  const w = window as unknown as { requestIdleCallback?: (cb: () => void) => number };
  if (typeof w.requestIdleCallback === "function") {
    w.requestIdleCallback(() => void ensureMd());
  } else {
    setTimeout(() => void ensureMd(), 400);
  }
});

// 流式输出：60ms 节流渲染，杜绝长回答每 24 字符全量重跑 markdown-it 拖高 CPU
const streamHtml = ref("");
let streamRenderTimer: ReturnType<typeof setTimeout> | null = null;
let streamRenderPending = "";

async function flushStreamRender() {
  streamRenderTimer = null;
  const v = streamRenderPending;
  if (!v) {
    streamHtml.value = "";
    return;
  }
  const m = await ensureMd();
  if (v !== streamRenderPending) return;
  if (!m) {
    streamHtml.value = escapePlain(v);
    return;
  }
  try {
    streamHtml.value = m.renderMarkdown(v, { resolveNote: () => null, attachmentsDir: "assets" });
  } catch {
    streamHtml.value = escapePlain(v);
  }
}

watch(
  () => agent.streamText,
  (v) => {
    streamRenderPending = v;
    if (!v) {
      if (streamRenderTimer) {
        clearTimeout(streamRenderTimer);
        streamRenderTimer = null;
      }
      streamHtml.value = "";
      return;
    }
    if (!streamRenderTimer) {
      streamRenderTimer = setTimeout(() => void flushStreamRender(), 60);
    }
  },
  { immediate: true },
);

watch(
  () => agent.sessionId,
  () => {
    if (htmlCache.size > 40) htmlCache.clear();
    if (plainBodyCache.size > 40) plainBodyCache.clear();
  },
);

let scrollRaf = 0;
function scheduleScrollBottom() {
  if (scrollRaf) return;
  scrollRaf = requestAnimationFrame(() => {
    scrollRaf = 0;
    const el = listEl.value;
    if (el) el.scrollTop = el.scrollHeight;
  });
}

onUnmounted(() => {
  if (streamRenderTimer) clearTimeout(streamRenderTimer);
  if (cacheBumpRaf) cancelAnimationFrame(cacheBumpRaf);
  if (scrollRaf) cancelAnimationFrame(scrollRaf);
  window.removeEventListener("emd-team-running", onTeamRunningEv);
});

function shortTime(iso: string): string {
  const d = new Date(iso);
  if (isNaN(d.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

// 实时思考流：开始思考时自动展开，正文出现后自动收起并跟随滚动
watch(
  () => agent.streamThinking,
  (v, prev) => {
    if (v && !prev) liveThinkOpen.value = true;
    if (v && liveThinkOpen.value) {
      void nextTick(() => {
        const el = liveThinkEl.value;
        if (el) el.scrollTop = el.scrollHeight;
      });
    }
  },
);
watch(
  () => agent.streamText,
  (v, prev) => {
    if (v && !prev && agent.streamThinking) liveThinkOpen.value = false;
  },
);

// 智能自动滚底：rAF 合并避免流式输出时每帧触发同步 layout reflow；向上翻看历史时不强行拽回
watch(
  () => [agent.items.length, agent.streamText, agent.streamThinking, agent.pendingCommand, agent.pendingEdit, agent.pendingTeam, agent.runningTeamId],
  ([len], [prevLen]) => {
    const el = listEl.value;
    if (!el) return;
    const nearBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
    if (nearBottom || len !== prevLen) {
      void nextTick(scheduleScrollBottom);
    }
  },
);

onMounted(() => {
  window.addEventListener("emd-team-running", onTeamRunningEv);
  void agent.refreshSessions();
  if (!agent.sessionId) agent.newSession();
});
</script>

<style scoped>
.ag-panel {
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.ag-mode-bar {
  display: flex;
  gap: 4px;
  padding: 5px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
  flex-shrink: 0;
}
.ag-mode-btn {
  flex: 1;
  height: 28px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  border-radius: var(--radius-s);
  border: 1px solid transparent;
  color: var(--text-muted);
  font-size: var(--font-ui-size);
  transition: background var(--anim-hover), color var(--anim-hover), border-color var(--anim-hover), transform var(--anim-press);
}
.ag-mode-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ag-mode-btn.is-active {
  background: var(--background-primary);
  border-color: var(--background-modifier-border);
  color: var(--interactive-accent);
  font-weight: 600;
}
.ag-mode-btn:active {
  transform: scale(0.96);
}
.ag-mode-badge {
  min-width: 15px;
  height: 15px;
  padding: 0 4px;
  border-radius: 8px;
  background: var(--text-success);
  color: var(--background-primary);
  font-size: 10px;
  font-weight: 700;
  line-height: 15px;
  text-align: center;
}
@media (hover: none) {
  .ag-mode-btn:active {
    transform: none;
  }
}
.ag-head {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 6px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.ag-session-select {
  flex: 1;
  min-width: 0;
  height: 26px;
  font-size: var(--font-ui-size);
}
.ag-tool-btn {
  width: 26px;
  height: 26px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.ag-tool-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ag-tool-btn:active {
  transform: scale(0.94);
}
.ag-engine-btn {
  height: 26px;
  max-width: 152px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 0 7px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-normal);
  font-size: var(--font-ui-smaller);
  font-family: var(--font-mono);
  flex-shrink: 0;
  transition: background var(--anim-hover), color var(--anim-hover), border-color var(--anim-hover), transform var(--anim-press);
}
.ag-engine-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--text-warning);
  flex-shrink: 0;
}
.ag-engine-dot.is-ready {
  background: var(--text-success);
}
.ag-engine-btn:hover,
.ag-engine-btn.is-open {
  background: var(--background-modifier-hover);
  border-color: var(--background-modifier-border-hover);
  color: var(--text-normal);
}
.ag-engine-btn:active {
  transform: scale(0.96);
}
.ag-engine-txt {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ag-bubble-ai :deep(.md-code-block) {
  margin: 6px 0;
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-s);
  background: var(--background-secondary);
  overflow: hidden;
}
.ag-bubble-ai :deep(.md-code-bar) {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 2px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  font-size: 10px;
  color: var(--text-faint);
}
.ag-bubble-ai :deep(.md-code-ops) {
  display: flex;
  gap: 4px;
}
.ag-bubble-ai :deep(.md-code-act) {
  padding: 1px 6px;
  border-radius: var(--radius-s);
  font-size: 10px;
  color: var(--text-muted);
}
.ag-bubble-ai :deep(.md-code-act:hover) {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ag-bubble-ai :deep(.md-code-block pre) {
  margin: 0;
  border-radius: 0;
}
.ag-list {
  flex: 1;
  overflow-y: auto;
  padding: 10px;
  display: flex;
  flex-direction: column;
  gap: 10px;
  contain: layout style;
}
.ag-placeholder {
  color: var(--text-muted);
  padding: 20px 10px;
  font-size: var(--font-ui-size);
  line-height: 1.65;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.ag-ph-title {
  text-align: center;
  color: var(--text-faint);
}
.ag-ph-tips {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 9px 11px;
  border-radius: var(--radius-m);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
}
.ag-ph-tips code {
  font-family: var(--font-mono);
  padding: 0 4px;
  border-radius: 3px;
  background: var(--background-secondary);
  color: var(--interactive-accent);
}
.ag-think-card {
  border: 1px solid var(--background-modifier-border);
  border-left: 2px solid var(--interactive-accent);
  border-radius: var(--radius-s);
  background: var(--background-secondary);
  overflow: hidden;
}
.ag-think-head {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 8px;
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  text-align: left;
  transition: color var(--anim-hover);
}
.ag-think-head:hover {
  color: var(--text-normal);
}
.ag-think-body {
  padding: 6px 9px;
  border-top: 1px solid var(--background-modifier-border);
  max-height: 170px;
  overflow-y: auto;
  font-size: var(--font-ui-smaller);
  line-height: 1.55;
  color: var(--text-faint);
  white-space: pre-wrap;
  overflow-wrap: break-word;
  user-select: text;
}
.ag-img-modal {
  position: fixed;
  inset: 0;
  z-index: 950;
  background: rgba(0, 0, 0, 0.75);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
}
.ag-img-modal img {
  max-width: 90vw;
  max-height: 86vh;
  border-radius: var(--radius-m);
  box-shadow: var(--shadow-l2);
}
.ag-msg {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.ag-msg-user {
  align-items: flex-end;
}
.ag-bubble {
  max-width: 100%;
  border-radius: var(--radius-m);
  padding: 8px 10px;
  font-size: var(--font-ui-size);
  line-height: 1.6;
  overflow-wrap: break-word;
  user-select: text;
  -webkit-user-select: text;
}
.ag-bubble-user {
  max-width: 94%;
  background: var(--interactive-accent-hover-alt);
  border: 1px solid var(--background-modifier-border);
  color: var(--text-normal);
  white-space: pre-wrap;
}
.ag-bubble-ai {
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
}
.ag-bubble-ai :deep(pre) {
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  background: var(--background-secondary);
  border-radius: var(--radius-s);
  padding: 8px;
  overflow-x: auto;
}
.ag-bubble-ai :deep(code) {
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
}
.ag-bubble-ai :deep(p) {
  margin: 0 0 6px;
}
.ag-bubble-ai :deep(p:last-child) {
  margin-bottom: 0;
}
/* 三点脉冲（替代旋转 spinner：重绘更少、视觉噪音更低） */
.ag-dots {
  display: inline-flex;
  gap: 3px;
  align-items: center;
}
.ag-dots i {
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background: var(--text-faint);
  animation: ag-dot-pulse var(--anim-loop) infinite;
}
.ag-dots i:nth-child(2) {
  animation-delay: 0.18s;
}
.ag-dots i:nth-child(3) {
  animation-delay: 0.36s;
}
@keyframes ag-dot-pulse {
  0%,
  60%,
  100% {
    opacity: 0.3;
    transform: translateY(0);
  }
  30% {
    opacity: 1;
    transform: translateY(-2px);
  }
}
@media (prefers-reduced-motion: reduce) {
  .ag-dots i {
    animation: none;
    opacity: 0.6;
  }
}
.ag-thinking {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--text-faint);
  font-size: var(--font-ui-size);
  padding: 4px 2px;
}
.ag-error {
  color: var(--text-error);
  font-size: var(--font-ui-smaller);
  padding: 6px 8px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
}

/* 工具调用块 */
.ag-tool {
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  overflow: hidden;
}
.ag-tool.is-rejected {
  opacity: 0.7;
}
.ag-tool-step {
  width: 15px;
  height: 15px;
  flex-shrink: 0;
  border-radius: 50%;
  background: var(--background-modifier-hover);
  color: var(--text-faint);
  font-size: 9px;
  line-height: 15px;
  text-align: center;
}
.ag-tool-status {
  margin-left: auto;
  padding: 0 5px;
  border-radius: var(--radius-s);
  font-size: 10px;
  line-height: 15px;
  flex-shrink: 0;
}
.ag-tool-status.is-ok {
  background: rgba(63, 185, 80, 0.16);
  color: var(--text-success);
}
.ag-tool-status.is-rejected {
  background: rgba(229, 83, 75, 0.16);
  color: var(--text-error);
}
.ag-tool-head {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 5px 8px;
  background: var(--background-primary);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
}
.ag-tool-head:hover {
  color: var(--text-normal);
}
.ag-tool-name {
  font-weight: 600;
  color: var(--interactive-accent);
  flex-shrink: 0;
}
.ag-tool-args {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--font-mono);
}
.ag-tool-body {
  border-top: 1px solid var(--background-modifier-border);
  max-height: 220px;
  overflow-y: auto;
}
.ag-pre {
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  padding: 8px;
  white-space: pre-wrap;
  overflow-wrap: break-word;
  color: var(--text-muted);
}
/* ---- B5.2「保存为按钮」：把命令固化成代码区头部的按钮 ---- */
.ag-tool-save {
  display: flex;
  justify-content: flex-end;
  padding: 0 8px 8px;
  border-top: 1px solid var(--background-modifier-border);
  padding-top: 6px;
}
.ag-save-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 22px;
  padding: 0 9px;
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-s);
  background: transparent;
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  cursor: pointer;
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.ag-save-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ag-save-btn:active {
  transform: scale(0.96);
}
@media (hover: none) {
  .ag-save-btn:active {
    transform: none;
  }
}
.ag-save-btn.is-done {
  color: var(--text-success);
  border-color: var(--text-success);
}

/* 用户气泡内附件徽标、图片缩略图与长轮次继续条 */
.ag-u-badges {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  margin-bottom: 5px;
}
.ag-u-badge {
  padding: 0 6px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  font-family: var(--font-mono);
  font-size: 11px;
  line-height: 18px;
  color: var(--text-muted);
}
.ag-u-badge.is-skill {
  border-color: var(--interactive-accent);
  color: var(--interactive-accent);
}
.ag-u-imgs {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
  margin-bottom: 5px;
}
.ag-u-img {
  max-width: 140px;
  max-height: 110px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  object-fit: cover;
  display: block;
  cursor: zoom-in;
}
.ag-continue-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 10px;
  border-radius: var(--radius-m);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
}

/* ========== M-5 AI 面板动效 ========== */
/* 红线7：AI 流式文字不做逐字动画（持续重排必掉帧），只对容器与卡片做入场 */

/* 工具调用结果卡：scale(0.98)→1 + 淡入，180ms */
.ag-tool {
  animation: ag-card-in var(--dur-base) var(--anim-ease-out);
}
@keyframes ag-card-in {
  from {
    opacity: 0;
    transform: scale(0.98);
  }
  to {
    opacity: 1;
    transform: scale(1);
  }
}

.ag-thinking {
  animation: ag-breathe var(--anim-loop) infinite;
}
@keyframes ag-breathe {
  0%,
  100% {
    opacity: 0.45;
  }
  50% {
    opacity: 1;
  }
}

/* 历史消息气泡入场；流式输出容器（.ag-msg-stream）不加动画，
   否则每帧更新都会重放入场动画造成闪烁 —— 只让新增消息有入场感 */
.ag-msg:not(.ag-msg-stream) {
  animation: ag-msg-in var(--dur-fast) var(--anim-ease-out);
  content-visibility: auto;
  contain-intrinsic-size: auto 64px;
}
@keyframes ag-msg-in {
  from {
    opacity: 0;
    transform: translateY(3px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}
</style>
