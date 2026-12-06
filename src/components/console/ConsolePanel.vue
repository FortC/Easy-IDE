<template>
  <div class="cs-panel" :class="{ 'is-collapsed': !ui.consoleVisible }" :style="{ height: height + 'px' }">
    <div
      class="cs-resizer"
      role="separator"
      aria-orientation="horizontal"
      :aria-valuenow="height"
      tabindex="0"
      @mousedown="startDrag"
      @dblclick="resetHeight"
      @keydown="onResizerKey"
    />
    <div class="cs-head">
      <div class="cs-tabs">
        <BaseTabs v-model="consoleTab" :items="consoleTabs" size="sm" aria-label="控制台视图" />
      </div>
      <span v-if="ui.consoleTab === 'output' && consoleStore.running.length > 0" class="cs-running">
        {{ tf("cs.running", { n: consoleStore.running.length }) }}
      </span>
      <div class="cs-actions">
        <template v-if="ui.consoleTab === 'output'">
          <!-- IDEA 风格轻量日志过滤 + 只看报错 -->
          <div class="cs-filter">
            <Icon name="search" :size="11" class="cs-filter-ic" />
            <input
              ref="filterInput"
              v-model="filterRaw"
              type="text"
              class="cs-filter-in"
              :placeholder="t('cs.filterPh')"
              @keydown.esc="filterRaw = ''"
            />
            <button v-if="filterRaw" class="cs-filter-x" @click="filterRaw = ''">
              <Icon name="x" :size="10" />
            </button>
          </div>
          <button
            class="cs-tool-btn"
            :class="{ 'is-active': onlyErrors }"
            :title="t('cs.onlyErr')"
            @click="onlyErrors = !onlyErrors"
          >
            <Icon name="alert-triangle" :size="13" />
          </button>
          <button
            class="cs-tool-btn"
            :title="t('cs.copyOut')"
            @click="copySmart"
          >
            <Icon name="copy" :size="13" />
          </button>
          <button
            v-if="hasAnyError"
            class="cs-tool-btn is-ai"
            :title="t('cs.askAi')"
            @click="askAiAboutError()"
          >
            <Icon name="zap" :size="13" />
          </button>
          <button
            v-for="r in consoleStore.running"
            :key="r.id"
            class="cs-tool-btn is-kill"
            :title="`${t('cs.kill')}：${r.label || r.command}`"
            :aria-label="`${t('cs.kill')}：${r.label || r.command}`"
            @click="confirmKillRun(r.id, r.label || r.command)"
          >
            <Icon name="square" :size="12" />
          </button>
          <button class="cs-tool-btn" :title="t('cs.clear')" @click="consoleStore.clear()">
            <Icon name="eraser" :size="13" />
          </button>
        </template>
        <template v-else-if="ui.consoleTab === 'terminal'">
          <button v-if="termDead" class="emd-btn" :title="t('cs.termRestart')" @click="restartTerm">
            <Icon name="refresh-cw" :size="11" /> {{ t("cs.termRestart") }}
          </button>
          <button class="cs-tool-btn" :title="t('cs.kill')" @click="killTerm">
            <Icon name="square" :size="13" />
          </button>
        </template>
        <template v-else>
          <button
            v-if="problems.length > 0"
            class="cs-tool-btn is-ai"
            title="让 AI 汇总分析当前所有问题并给出修复方案"
            @click="askAiFixAllProblems"
          >
            <Icon name="zap" :size="13" />
          </button>
          <button class="cs-tool-btn" :title="t('cs.clear')" @click="consoleStore.clear()">
            <Icon name="eraser" :size="13" />
          </button>
        </template>
        <!-- 收起：仅降高度，结构保留（底部面板为常驻三页签结构） -->
        <button
          class="cs-tool-btn"
          :title="ui.consoleVisible ? t('cs.hide') : t('cs.show')"
          @click="ui.consoleVisible = !ui.consoleVisible"
        >
          <Icon :name="ui.consoleVisible ? 'chevron-down' : 'chevron-up'" :size="13" />
        </button>
      </div>
    </div>

    <!-- 输出视图：虚拟滚动 + 自由划选复制 + 水平滚动 + Java/TS 堆栈点击跳转 + 右键菜单 -->
    <div v-show="ui.consoleTab === 'output'" class="cs-body cs-virtual">
      <div v-if="consoleStore.runs.length === 0" class="cs-empty">{{ t("cs.empty") }}</div>
      <div v-else-if="outputRows.length === 0" class="cs-empty">{{ t("cs.noMatch") }}</div>
      <template v-else>
        <div
          ref="bodyEl"
          class="cs-vp"
          tabindex="0"
          @scroll="onOutputScroll"
          @mousedown="onVpMouseDown"
          @keydown="onVpKeyDown"
        >
          <!-- 行高探针：不可见但参与布局，用于实测行高 -->
          <span ref="lineProbe" class="cs-line cs-probe" aria-hidden="true">0</span>
          <div class="cs-vp-inner" :style="{ height: vl.totalH.value + 'px' }">
            <div class="cs-vp-win" :style="{ transform: `translateY(${vl.offsetY.value}px)` }">
              <div
                v-for="(row, vi) in visibleRows"
                :key="row.key"
                class="cs-line"
                :class="{
                  'is-err': row.lvl === 'err',
                  'is-warn': row.lvl === 'warn',
                  'is-head': row.head,
                }"
                @contextmenu.prevent="openCtx($event, vl.start.value + vi)"
              >
                <template v-if="row.head">
                  <span class="cs-status" :class="'is-' + row.status">{{ statusLabel(row.status ?? 'running') }}</span>
                  <span class="cs-cmd">{{ row.text }}</span>
                  <span v-if="row.status !== 'running' && row.code !== null" class="cs-code">
                    exit {{ row.code }}
                  </span>
                </template>
                <template v-else>
                  <template v-if="row.link">
                    <span>{{ row.link.before }}</span>
                    <span
                      class="cs-link"
                      :title="`${row.link.file}:${row.link.line}`"
                      @click="onStackLinkClick(row.link.file, row.link.line)"
                    >{{ row.link.match }}</span>
                    <span>{{ row.link.after }}</span>
                  </template>
                  <template v-else>{{ row.text }}</template>
                </template>
              </div>
            </div>
          </div>
        </div>
        <button
          v-show="!atBottom"
          class="cs-jump-bottom"
          :title="t('cs.jumpBottom')"
          @click="jumpToBottom"
        >
          <Icon name="chevron-down" :size="13" />
        </button>
      </template>
    </div>

    <!-- 问题视图：从运行输出中增量抽取诊断行，支持自由划选复制与点击跳转 -->
    <div v-show="ui.consoleTab === 'problems'" class="cs-body cs-problems">
      <div v-if="problems.length === 0" class="cs-empty">{{ t("cs.noProblems") }}</div>
      <div
        v-for="(p, i) in problems"
        :key="i"
        class="cs-problem"
        :class="{ 'is-clickable': !!p.file, 'is-err': p.severity !== 'warn' }"
        @click="onProblemClick(p)"
      >
        <Icon name="alert-triangle" :size="12" class="cs-problem-icon" />
        <span v-if="p.loc" class="cs-problem-loc">{{ p.loc }}</span>
        <span class="cs-problem-msg">{{ p.msg }}</span>
        <button
          class="cs-problem-act is-ai"
          title="让 AI 诊断并修复此问题"
          @click.stop="askAiAboutProblem(p)"
        >
          <Icon name="zap" :size="11" />
        </button>
        <button
          class="cs-problem-act"
          :title="t('c.copy')"
          @click.stop="copyText(p.loc ? `${p.loc} ${p.msg}` : p.msg, 1)"
        >
          <Icon name="copy" :size="11" />
        </button>
      </div>
    </div>

    <!-- 终端视图 -->
    <div v-show="ui.consoleTab === 'terminal'" class="cs-term-body">
      <div ref="termHost" class="cs-term-host" />
    </div>

    <!-- 输出区右键菜单（对标 IDEA：复制选中 / 复制当前行 / 复制报错堆栈 / 复制全部 / AI 分析） -->
    <Teleport to="body">
      <div v-if="ctx.open" class="cs-menu" :style="ctxPos" @mousedown.stop>
        <button v-if="ctx.selText" class="cs-menu-row" @click="copySelFromCtx">
          <Icon name="copy" :size="12" /><span>{{ t("cs.copySel") }}</span>
        </button>
        <button v-if="ctx.rowIdx >= 0" class="cs-menu-row" @click="copyRowFromCtx">
          <Icon name="file-text" :size="12" /><span>{{ t("cs.copyLine") }}</span>
        </button>
        <button class="cs-menu-row" @click="copyStackFromCtx">
          <Icon name="alert-triangle" :size="12" /><span>{{ t("cs.copyStack") }}</span>
        </button>
        <button class="cs-menu-row" @click="copyAllFromCtx">
          <Icon name="copy" :size="12" /><span>{{ t("cs.copyAll") }}</span>
        </button>
        <div class="cs-menu-sep" />
        <button class="cs-menu-row is-accent" @click="askAiFromCtx">
          <Icon name="zap" :size="12" /><span>{{ t("cs.askAi") }}</span>
        </button>
        <button class="cs-menu-row" @click="clearFromCtx">
          <Icon name="eraser" :size="12" /><span>{{ t("cs.clear") }}</span>
        </button>
      </div>
    </Teleport>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watch } from "vue";
import type { TermSession } from "../../lib/termHost";
import Icon from "../common/Icon.vue";
import BaseTabs from "../common/BaseTabs.vue";
import { useUiStore } from "../../stores/ui";
import {
  classifyLogLevel,
  useConsoleStore,
  type ConsoleProblem,
  type RunStatus,
} from "../../stores/console";
import { useEditorStore } from "../../stores/editor";
import { useVaultStore } from "../../stores/vault";
import { useSettingsStore } from "../../stores/settings";
import { api } from "../../ipc/tauri";
import { useVirtualList } from "../../lib/useVirtualList";
import { t, tf } from "../../i18n";

const ui = useUiStore();
const consoleStore = useConsoleStore();
const editor = useEditorStore();
const vault = useVaultStore();
const settings = useSettingsStore();
const height = ref(200);
const bodyEl = ref<HTMLElement>();
const termHost = ref<HTMLElement>();
const filterInput = ref<HTMLInputElement>();
const termDead = ref(false);

// 日志过滤（80ms 去抖，避免每键重扫数千行）
const filterRaw = ref("");
const filterKey = ref("");
const onlyErrors = ref(false);
let filterTimer: ReturnType<typeof setTimeout> | null = null;
watch(filterRaw, (v) => {
  if (filterTimer) clearTimeout(filterTimer);
  filterTimer = setTimeout(() => {
    filterKey.value = v.trim().toLowerCase();
  }, 80);
});

/** 控制台页签（问题页签仅代码语境出现） */
const consoleTab = computed({
  get: () => ui.consoleTab,
  set: (v: string) => (ui.consoleTab = v as typeof ui.consoleTab),
});

function toRelFile(rawPath: string): string {
  const norm = rawPath.trim().replace(/\\/g, "/").replace(/^\/([A-Za-z]:\/)/, "$1");
  const rootNorm = vault.root.replace(/\\/g, "/").replace(/\/+$/, "");
  if (rootNorm && norm.toLowerCase().startsWith(rootNorm.toLowerCase() + "/")) {
    return norm.slice(rootNorm.length + 1);
  }
  return norm.replace(/^\/+/, "");
}

/** 增量缓存的问题列表：直接汇总各 run 已缓存的 problems，避免每行输出全量正则重扫 */
const problems = computed<ConsoleProblem[]>(() => {
  void consoleStore.rev;
  const out: ConsoleProblem[] = [];
  for (const run of consoleStore.runs) {
    for (const p of run.problems) {
      out.push(p.file ? { ...p, file: toRelFile(p.file) } : p);
      if (out.length >= 200) return out;
    }
  }
  return out;
});

const hasAnyError = computed(() => problems.value.length > 0);

const consoleTabs = computed(() => {
  const items: { key: string; label: string; badge?: number }[] = [
    { key: "output", label: t("cs.tabOutput") },
    { key: "terminal", label: t("cs.tabTerminal") },
  ];
  if (ui.showProblemTab) {
    items.push({ key: "problems", label: t("cs.tabProblems"), badge: problems.value.length });
  }
  return items;
});

// 交互终端会话（首次切入「终端」页签时按需懒加载 termHost + xterm）
let termSession: TermSession | null = null;
let termCreating = false;
let unmounted = false;

function statusLabel(s: string): string {
  if (s === "running") return t("cs.stRunning");
  if (s === "ready") return t("cs.stReady");
  if (s === "failed") return t("cs.stFailed");
  if (s === "killed") return t("cs.stKilled");
  return t("cs.stDone");
}

async function openFileAtLine(file: string, line?: number) {
  const rel = toRelFile(file);
  const lineOpt = line && line > 0 ? { line: line - 1 } : null;
  try {
    await editor.openNote(rel, lineOpt);
    ui.view = "editor";
    return;
  } catch {
    /* 按文件名回退检索 */
  }
  const base = rel.split("/").pop() ?? rel;
  try {
    const hits = await api.codeFileSearch(base, 8);
    const hit = hits.find((h) => h.name === base) ?? hits[0];
    if (hit) {
      await editor.openNote(hit.path, lineOpt);
      ui.view = "editor";
    }
  } catch {
    /* 忽略 */
  }
}

function onProblemClick(p: ConsoleProblem) {
  if (window.getSelection()?.toString()) return;
  if (p.file) void openFileAtLine(p.file, p.line);
}

function onStackLinkClick(file: string, line: number) {
  if (window.getSelection()?.toString()) return;
  void openFileAtLine(file, line);
}

let cleanupDrag: (() => void) | null = null;
function startDrag(e: MouseEvent) {
  e.preventDefault();
  ui.consoleVisible = true;
  const startY = e.clientY;
  const startH = height.value;
  let raf = 0;
  let nextH = startH;
  document.body.classList.add("is-resizing", "is-row-resizing");
  const onMove = (ev: MouseEvent) => {
    nextH = Math.min(540, Math.max(120, startH - (ev.clientY - startY)));
    if (raf) return;
    raf = requestAnimationFrame(() => {
      raf = 0;
      height.value = nextH;
    });
  };
  const onUp = () => {
    if (raf) {
      cancelAnimationFrame(raf);
      raf = 0;
      height.value = nextH;
    }
    document.body.classList.remove("is-resizing", "is-row-resizing");
    window.removeEventListener("mousemove", onMove);
    window.removeEventListener("mouseup", onUp);
    cleanupDrag = null;
  };
  cleanupDrag = onUp;
  window.addEventListener("mousemove", onMove);
  window.addEventListener("mouseup", onUp);
}

// ---- 输出虚拟滚动 + 可见行堆栈链接解析 ----
interface StackLink {
  before: string;
  match: string;
  after: string;
  file: string;
  line: number;
}

interface OutputRow {
  key: string;
  text: string;
  lvl: "err" | "warn" | "normal";
  head?: boolean;
  status?: RunStatus;
  code?: number | null;
  link?: StackLink | null;
}

/** 仅对当前可视区 ~25 行解析文件行号链接，零全量开销 */
const STACK_RE =
  /\(([A-Za-z0-9_$-]+\.(?:java|kt|groovy|scala)):(\d+)\)|([A-Za-z0-9_./\\-]+\.(?:java|kt|ts|tsx|js|jsx|vue|rs|py)):\[(\d+),\d+\]|([A-Za-z0-9_$-]+\.(?:java|kt|ts|tsx|js|jsx|vue|rs|py)):(\d+)/;

function parseStackLink(text: string): StackLink | null {
  const m = STACK_RE.exec(text);
  if (!m) return null;
  const file = m[1] || m[3] || m[5];
  const line = Number(m[2] || m[4] || m[6]);
  if (!file || !line) return null;
  const idx = m.index;
  const raw = m[0];
  return {
    before: text.slice(0, idx),
    match: raw,
    after: text.slice(idx + raw.length),
    file,
    line,
  };
}

const lineProbe = ref<HTMLElement>();

const outputRows = computed<OutputRow[]>(() => {
  void consoleStore.rev;
  const q = filterKey.value;
  const errOnly = onlyErrors.value;
  const rows: OutputRow[] = [];
  for (const run of consoleStore.runs) {
    const headTitle = run.label ? `${run.label} — ${run.command}` : run.command;
    if (!q && !errOnly) {
      rows.push({
        key: `${run.id}:head`,
        text: headTitle,
        lvl: "normal",
        head: true,
        status: run.status,
        code: run.code,
      });
    }
    for (let i = 0; i < run.lines.length; i++) {
      const l = run.lines[i];
      const lvl = l.lvl ?? classifyLogLevel(l.line, l.stderr);
      if (errOnly && lvl !== "err") continue;
      if (q && !l.line.toLowerCase().includes(q)) continue;
      rows.push({ key: `${run.id}:${i}`, text: l.line, lvl });
    }
  }
  return rows;
});

const rowCount = computed(() => outputRows.value.length);
const vl = useVirtualList(rowCount, lineProbe, { viewport: bodyEl });

/** 仅为可视区 ~25 行附加可点击源码跳转信息 */
const visibleRows = computed(() =>
  outputRows.value.slice(vl.start.value, vl.end.value).map((r) =>
    r.head ? r : { ...r, link: parseStackLink(r.text) },
  ),
);

/** 划选期间暂停自动滚底，避免新日志打断复制选区 */
const atBottom = ref(true);
let isSelecting = false;

function hasConsoleSelection(): boolean {
  const sel = window.getSelection();
  if (!sel || sel.isCollapsed || !sel.toString()) return false;
  const el = bodyEl.value;
  return !!(el && sel.anchorNode && el.contains(sel.anchorNode));
}

function onVpMouseDown() {
  isSelecting = true;
}
function onWinMouseUp() {
  isSelecting = false;
}

watch(
  () => rowCount.value,
  () => {
    if (atBottom.value && !isSelecting && !hasConsoleSelection()) {
      void nextTick(() => jumpToBottom());
    }
  },
);

function jumpToBottom() {
  const el = bodyEl.value;
  if (!el) return;
  atBottom.value = true;
  el.scrollTop = el.scrollHeight;
}

function onOutputScroll() {
  vl.onScroll();
  const el = bodyEl.value;
  if (!el) return;
  atBottom.value = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
}

// ---- 复制 / 报错堆栈抽取 / AI 诊断 / 右键菜单 ----
async function copyText(text: string, lineCount?: number) {
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    const n = lineCount ?? text.split(/\r?\n/).length;
    ui.notify(tf("cs.copied", { n }), "success");
  } catch (e) {
    ui.notify(String(e), "error");
  }
}

function getSelectedConsoleText(): string {
  const sel = window.getSelection();
  if (!sel || sel.isCollapsed) return "";
  const el = bodyEl.value;
  if (!el || !sel.anchorNode || !el.contains(sel.anchorNode)) return "";
  return sel.toString();
}

function copySmart() {
  const sel = getSelectedConsoleText();
  if (sel) {
    void copyText(sel);
    return;
  }
  const text = outputRows.value.map((r) => r.text).join("\n");
  if (text) void copyText(text, outputRows.value.length);
}

/** 提取指定行附近的完整报错堆栈块（若未指定则取日志中最后一段错误堆栈） */
function extractErrorStack(anchorIdx?: number): string {
  const rows = outputRows.value;
  if (!rows.length) return "";
  let idx = typeof anchorIdx === "number" && anchorIdx >= 0 && anchorIdx < rows.length ? anchorIdx : -1;
  if (idx < 0 || rows[idx].lvl !== "err") {
    for (let i = rows.length - 1; i >= 0; i--) {
      if (rows[i].lvl === "err") {
        idx = i;
        break;
      }
    }
  }
  if (idx < 0) return "";
  let start = idx;
  while (start > 0 && !rows[start - 1].head) {
    const prev = rows[start - 1];
    if (prev.lvl === "err" || /^\S+\s+\d{1,2},\s+\d{4}/.test(prev.text.trim())) {
      start--;
      if (idx - start >= 80) break;
    } else {
      break;
    }
  }
  let end = idx;
  while (end + 1 < rows.length && !rows[end + 1].head) {
    const nxt = rows[end + 1];
    if (nxt.lvl === "err" || /^\s*(?:at\s+|Caused by:|\.\.\.\s+\d+\s+more)/.test(nxt.text)) {
      end++;
      if (end - start >= 120) break;
    } else {
      break;
    }
  }
  return rows
    .slice(start, end + 1)
    .map((r) => r.text)
    .join("\n");
}

async function askAiAboutError(customSnippet?: string) {
  const snippet = (customSnippet || getSelectedConsoleText() || extractErrorStack() || consoleStore.tail).trim();
  if (!snippet) {
    ui.notify(t("cs.noErr"), "info");
    return;
  }
  const { useAgentStore } = await import("../../stores/agent");
  const agent = useAgentStore();
  agent.openPanel();
  const clipped = snippet.length > 4000 ? snippet.slice(-4000) : snippet;
  await agent.run(`请帮我分析以下控制台报错原因并给出具体修复方案：\n\`\`\`\n${clipped}\n\`\`\``);
}

async function askAiAboutProblem(p: ConsoleProblem) {
  const { useAgentStore } = await import("../../stores/agent");
  const agent = useAgentStore();
  agent.openPanel();
  const where = p.file ? `${toRelFile(p.file)}${p.line ? `:${p.line}` : ""}` : p.loc;
  const tail = consoleStore.tail.slice(-1600);
  const prompt = where
    ? `请帮我定位并修复以下编译/运行问题：\n- 位置：${where}\n- 信息：${p.msg}\n\n最近控制台片段：\n\`\`\`\n${tail}\n\`\`\``
    : `请帮我分析以下报错并给出修复方案：\n- 信息：${p.msg}\n\n最近控制台片段：\n\`\`\`\n${tail}\n\`\`\``;
  await agent.run(prompt);
}

async function askAiFixAllProblems() {
  if (!problems.value.length) return;
  const summary = problems.value
    .slice(0, 20)
    .map((p, idx) => `${idx + 1}. ${p.loc ? `[${p.loc}] ` : ""}${p.msg}`)
    .join("\n");
  const { useAgentStore } = await import("../../stores/agent");
  const agent = useAgentStore();
  agent.openPanel();
  await agent.run(`当前控制台共有 ${problems.value.length} 条诊断问题，请帮我按根因归类并逐一给出具体修复方案：\n\n${summary}`);
}

function onVpKeyDown(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
    e.preventDefault();
    filterInput.value?.focus();
    filterInput.value?.select();
    return;
  }
  // 虚拟列表下 Ctrl+A 直接复制全部过滤后日志，避免原生全选漏掉视口外的行
  if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === "c") {
    e.preventDefault();
    copySmart();
  }
}

const ctx = reactive({ open: false, x: 0, y: 0, rowIdx: -1, selText: "" });
const ctxPos = computed(() => ({ left: `${ctx.x}px`, top: `${ctx.y}px` }));

function openCtx(e: MouseEvent, rowIdx: number) {
  const sel = getSelectedConsoleText();
  ctx.selText = sel;
  ctx.rowIdx = rowIdx;
  ctx.x = Math.max(8, Math.min(e.clientX, window.innerWidth - 190));
  ctx.y = Math.max(8, Math.min(e.clientY, window.innerHeight - 210));
  ctx.open = true;
}
function closeCtx() {
  ctx.open = false;
}
function copySelFromCtx() {
  const s = ctx.selText;
  ctx.open = false;
  if (s) void copyText(s);
}
function copyRowFromCtx() {
  const row = outputRows.value[ctx.rowIdx];
  ctx.open = false;
  if (row) void copyText(row.text, 1);
}
function copyStackFromCtx() {
  const idx = ctx.rowIdx;
  ctx.open = false;
  const stack = extractErrorStack(idx);
  if (stack) void copyText(stack);
  else ui.notify(t("cs.noErr"), "info");
}
function copyAllFromCtx() {
  ctx.open = false;
  const all = outputRows.value.map((r) => r.text).join("\n");
  if (all) void copyText(all, outputRows.value.length);
}
function askAiFromCtx() {
  const snippet = ctx.selText || extractErrorStack(ctx.rowIdx);
  ctx.open = false;
  void askAiAboutError(snippet);
}
function clearFromCtx() {
  ctx.open = false;
  consoleStore.clear();
}

const DEFAULT_H = 200;
function resetHeight() {
  ui.consoleVisible = true;
  height.value = DEFAULT_H;
}

function onResizerKey(e: KeyboardEvent) {
  const step = e.shiftKey ? 40 : 10;
  if (e.key === "ArrowUp") height.value = Math.min(540, height.value + step);
  else if (e.key === "ArrowDown") height.value = Math.max(120, height.value - step);
  else if (e.key === "Home") height.value = DEFAULT_H;
  else return;
  e.preventDefault();
  ui.consoleVisible = true;
}

// ---- 终端（按需懒加载） ----
watch(
  () => settings.data.theme,
  (th) => {
    void nextTick(() => termSession?.setTheme(th));
  },
);

async function ensureTerminal() {
  if (termSession || termCreating || !termHost.value) return;
  termCreating = true;
  try {
    const { mountTerminal } = await import("../../lib/termHost");
    if (unmounted || !termHost.value) return;
    termDead.value = false;
    termSession = await mountTerminal(termHost.value, settings.data.theme, () => {
      termDead.value = true;
    });
  } finally {
    termCreating = false;
  }
}

async function confirmKillRun(id: number, name: string) {
  const ok = await ui.confirm(`确定停止正在运行的进程「${name}」？`, {
    title: "确认停止进程",
    danger: true,
    confirmText: "停止",
  });
  if (!ok) return;
  consoleStore.kill(id);
  ui.notify(`已停止「${name}」`, "info");
}

async function killTerm() {
  if (!termSession || termDead.value) return;
  const ok = await ui.confirm("确定终止当前终端会话？终端内正在运行的命令将会中断。", {
    title: "确认终止终端",
    danger: true,
    confirmText: "终止",
  });
  if (!ok) return;
  termSession.kill();
  ui.notify("已终止终端会话", "info");
}

function restartTerm() {
  termSession?.dispose();
  termSession = null;
  termDead.value = false;
  void nextTick(ensureTerminal);
}

async function runInTerminal(cmd: string) {
  ui.consoleTab = "terminal";
  ui.consoleVisible = true;
  await nextTick();
  if (termDead.value) {
    termSession?.dispose();
    termSession = null;
    termDead.value = false;
  }
  await ensureTerminal();
  // 等待 ConPTY 提示符就绪后再写入命令
  setTimeout(() => {
    termSession?.write(cmd.endsWith("\r") ? cmd : `${cmd}\r`);
    termSession?.focus();
  }, 120);
}

function onTerminalRunEvent(e: Event) {
  const cmd = (e as CustomEvent<string>).detail;
  if (typeof cmd === "string" && cmd.trim()) {
    void runInTerminal(cmd.trim());
  }
}

onMounted(() => {
  window.addEventListener("mouseup", onWinMouseUp);
  window.addEventListener("mousedown", closeCtx);
  window.addEventListener("emd-terminal-run", onTerminalRunEvent);
  if (ui.pendingTerminalCmd) {
    const cmd = ui.pendingTerminalCmd;
    ui.pendingTerminalCmd = "";
    void runInTerminal(cmd);
  } else if (ui.consoleTab === "terminal" && ui.consoleVisible) {
    void nextTick(() => ensureTerminal());
  }
});

onUnmounted(() => {
  unmounted = true;
  if (filterTimer) clearTimeout(filterTimer);
  if (filterTimer) clearTimeout(filterTimer);
  cleanupDrag?.();
  window.removeEventListener("mouseup", onWinMouseUp);
  window.removeEventListener("mousedown", closeCtx);
  window.removeEventListener("emd-terminal-run", onTerminalRunEvent);
  termSession?.dispose();
  termSession = null;
});

watch(
  () => [ui.consoleTab, ui.consoleVisible],
  ([tab, visible]) => {
    if (tab === "terminal" && visible) {
      void nextTick(() => ensureTerminal());
    }
  },
);
</script>

<style scoped>
.cs-problems {
  user-select: text;
  -webkit-user-select: text;
}
.cs-problem {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  padding: 3px 8px;
  font-size: var(--font-ui-size);
  line-height: 1.5;
  user-select: text;
  -webkit-user-select: text;
}
.cs-problem:hover {
  background: var(--background-modifier-hover);
}
.cs-problem-icon {
  color: var(--text-warning);
  flex-shrink: 0;
  margin-top: 2px;
}
.cs-problem.is-err .cs-problem-icon {
  color: var(--text-error);
}
.cs-problem.is-clickable {
  cursor: pointer;
}
.cs-problem-loc {
  flex-shrink: 0;
  color: var(--text-accent);
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
}
.cs-problem-msg {
  flex: 1;
  min-width: 0;
  color: var(--text-normal);
  word-break: break-word;
}
.cs-problem-act {
  opacity: 0;
  width: 20px;
  height: 20px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  flex-shrink: 0;
  transition: opacity var(--anim-hover), background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.cs-problem-act.is-ai {
  color: var(--text-accent);
}
.cs-problem:hover .cs-problem-act {
  opacity: 1;
}
.cs-problem-act:hover {
  background: var(--background-primary);
  color: var(--text-normal);
}
.cs-problem-act.is-ai:hover {
  color: var(--text-accent-hover);
}
.cs-problem-act:active {
  transform: scale(0.92);
}
@media (hover: none) {
  .cs-problem-act {
    opacity: 1;
  }
  .cs-problem-act:active {
    transform: none;
  }
}
.cs-panel {
  position: relative;
  border-top: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  overflow: hidden;
}
.cs-panel.is-collapsed {
  height: 33px !important;
}
.cs-panel.is-collapsed .cs-body,
.cs-panel.is-collapsed .cs-term-body {
  display: none;
}
.cs-resizer {
  position: absolute;
  top: -3px;
  left: 0;
  right: 0;
  height: 6px;
  cursor: row-resize;
  z-index: 20;
}
.cs-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 2px 10px;
  background: var(--background-secondary);
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.cs-tabs {
  display: flex;
  gap: var(--space-1);
}
.cs-running {
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  white-space: nowrap;
}
.cs-actions {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 4px;
  min-width: 0;
}
.cs-filter {
  display: flex;
  align-items: center;
  gap: 4px;
  height: 22px;
  width: 148px;
  padding: 0 6px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
}
.cs-filter:focus-within {
  border-color: var(--interactive-accent);
}
.cs-filter-ic {
  color: var(--text-faint);
  flex-shrink: 0;
}
.cs-filter-in {
  flex: 1;
  min-width: 0;
  height: 100%;
  padding: 0;
  border: none;
  background: transparent;
  font-size: var(--font-ui-smaller);
  color: var(--text-normal);
}
.cs-filter-in:focus {
  outline: none;
}
.cs-filter-x {
  display: flex;
  align-items: center;
  color: var(--text-faint);
}
.cs-filter-x:hover {
  color: var(--text-normal);
}
.cs-tool-btn {
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  flex-shrink: 0;
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.cs-tool-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.cs-tool-btn.is-active {
  background: var(--interactive-accent-hover-alt);
  color: var(--text-error);
}
.cs-tool-btn.is-ai {
  color: var(--text-accent);
}
.cs-tool-btn.is-kill {
  color: var(--text-error);
}
.cs-tool-btn.is-kill:hover {
  background: var(--background-modifier-hover);
  color: var(--text-error);
}
.cs-tool-btn:active {
  transform: scale(0.92);
}
@media (hover: none) {
  .cs-tool-btn:active {
    transform: none;
  }
}
.cs-body {
  flex: 1;
  overflow-y: auto;
  padding: 4px 0 8px;
}
.cs-empty {
  color: var(--text-faint);
  text-align: center;
  padding: 18px 8px;
  font-size: var(--font-ui-size);
}
/* ---- 输出虚拟滚动：等高行 + 水平滚动 + 自由划选复制 ---- */
.cs-virtual {
  position: relative;
  padding: 0;
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
}
.cs-vp {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 4px 0 8px;
  outline: none;
  user-select: text;
  -webkit-user-select: text;
  cursor: text;
}
.cs-vp-inner {
  position: relative;
  min-width: 100%;
}
.cs-vp-win {
  position: absolute;
  top: 0;
  left: 0;
  min-width: 100%;
  width: max-content;
  will-change: transform;
}
.cs-line {
  display: block;
  height: 18px;
  line-height: 18px;
  padding: 0 12px;
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  color: var(--text-normal);
  white-space: pre;
  user-select: text;
  -webkit-user-select: text;
}
.cs-line:hover {
  background: var(--background-modifier-hover);
}
.cs-line.is-err {
  color: var(--text-error);
  background: var(--cs-err-bg);
}
.cs-line.is-warn {
  color: var(--text-warning);
  background: var(--cs-warn-bg);
}
.cs-link {
  color: var(--link-color);
  text-decoration: underline;
  cursor: pointer;
}
.cs-link:hover {
  color: var(--link-color-hover);
}
.cs-probe {
  position: absolute;
  visibility: hidden;
  pointer-events: none;
  top: 0;
  left: 0;
}
.cs-line.is-head {
  font-family: var(--font-ui);
  background: var(--background-secondary);
  display: flex;
  align-items: center;
  gap: var(--space-3);
}
.cs-jump-bottom {
  position: absolute;
  right: var(--space-4);
  bottom: var(--space-4);
  width: 26px;
  height: 26px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 50%;
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  color: var(--text-muted);
  box-shadow: var(--shadow-l1);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.cs-jump-bottom:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.cs-jump-bottom:active {
  transform: scale(0.92);
}
@media (hover: none) {
  .cs-jump-bottom:active {
    transform: none;
  }
}
.cs-status {
  flex-shrink: 0;
  font-size: var(--font-ui-smaller);
  border-radius: var(--radius-s);
  padding: 1px 6px;
  background: var(--background-modifier-hover);
  color: var(--text-muted);
}
.cs-status.is-running {
  background: var(--interactive-accent-hover-alt);
  color: var(--interactive-accent);
}
.cs-status.is-ready {
  color: var(--text-success);
}
.cs-status.is-failed {
  color: var(--text-error);
}
.cs-cmd {
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  color: var(--text-normal);
  white-space: pre;
}
.cs-code {
  margin-left: auto;
  flex-shrink: 0;
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  font-family: var(--font-mono);
}
.cs-term-body {
  flex: 1;
  min-height: 0;
  padding: 2px 6px;
}
.cs-term-host {
  height: 100%;
}
/* ---- 右键菜单 ---- */
.cs-menu {
  position: fixed;
  z-index: 360;
  min-width: 172px;
  padding: 4px;
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  background: var(--background-secondary);
  box-shadow: var(--shadow-l2);
  animation: cs-menu-in var(--anim-enter);
}
@keyframes cs-menu-in {
  from {
    opacity: 0;
    transform: translateY(-4px);
  }
}
.cs-menu-row {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 5px 8px;
  border-radius: var(--radius-s);
  color: var(--text-normal);
  font-size: var(--font-ui-size);
  text-align: left;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.cs-menu-row:hover {
  background: var(--background-modifier-hover);
}
.cs-menu-row.is-accent {
  color: var(--text-accent);
}
.cs-menu-row:active {
  transform: scale(0.98);
}
@media (hover: none) {
  .cs-menu-row:active {
    transform: none;
  }
}
.cs-menu-sep {
  height: 1px;
  margin: 4px 6px;
  background: var(--background-modifier-border);
}
</style>
