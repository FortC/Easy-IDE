<template>
  <!-- role=status：分支名/字数等状态变化对读屏可见 -->
  <div class="statusbar" role="status" aria-live="off">
    <div class="sb-left">
      <button
        v-if="vault.vcsBranch || vault.vcsRevision"
        class="sb-btn sb-branch"
        title="打开版本控制面板"
        @click="openVcs"
      >
        <Icon name="git-branch" :size="11" /> {{ vcsLabel }}
      </button>
      <span v-if="ui.busyTask" class="sb-item sb-busy">
        <span class="sb-dots"><i /><i /><i /></span> {{ ui.busyTask }}
      </span>
      <span v-if="sync.running" class="sb-item sb-sync">
        <Icon name="refresh-cw" :size="12" /> {{ sync.message || t("ai.thinking") }}
        <template v-if="sync.total > 0">（{{ sync.done }}/{{ sync.total }}）</template>
      </span>
      <span v-else-if="sync.lastError" class="sb-item sb-sync-err" :title="sync.lastError">
        <Icon name="alert-triangle" :size="12" /> {{ t("sb.syncFail") }}
      </span>
      <button
        v-if="ui.context === 'dev' && consoleStore.problemCount > 0"
        class="sb-btn sb-prob"
        :title="`控制台共有 ${consoleStore.problemCount} 条问题，点击展开查看`"
        @click="openProblems"
      >
        <Icon name="alert-triangle" :size="11" /> {{ consoleStore.problemCount }}
      </button>
      <span v-if="editor.saving" class="sb-item">{{ t("sb.saving") }}</span>
      <span v-else-if="editor.isDirty" class="sb-item sb-dirty">{{ t("sb.unsaved") }}</span>
    </div>

    <div class="sb-right">
      <!-- 对标 IDEA：光标行列号与选区字数，点击即可内联跳行 -->
      <template v-if="editor.isOpen && ui.view === 'editor'">
        <form v-if="jumpingLine" class="sb-goto" @submit.prevent="confirmGoto">
          <span>行:列</span>
          <input
            ref="gotoInput"
            v-model="gotoVal"
            type="text"
            class="sb-goto-in"
            placeholder="行 或 行:列"
            @keydown.esc="jumpingLine = false"
            @blur="jumpingLine = false"
          />
        </form>
        <button v-else class="sb-btn" title="点击跳转到指定行或行:列 (Ctrl+Alt+G)" @click="startGoto">
          {{ editor.cursorLine }}:{{ editor.cursorCol
          }}<template v-if="editor.selectionChars > 0">（已选 {{ editor.selectionChars }}）</template>
        </button>
      </template>

      <button
        v-if="bmCount > 0"
        class="sb-btn"
        title="查看工作区书签 (Shift+F11 · F11 切换当前行)"
        @click="ui.bookmarksOpen = true"
      >
        <Icon name="bookmark" :size="11" /> {{ bmCount }}
      </button>

      <button
        v-if="ui.context === 'note' && backlinkCount > 0"
        class="sb-btn"
        title="查看反向链接"
        @click="openBacklinks"
      >
        <Icon name="link" :size="11" /> {{ tf("sb.backlinks", { n: backlinkCount }) }}
      </button>
      <span v-if="ui.context === 'note' && isMd" class="sb-item">
        {{ tf("sb.words", { n: editor.wordCount }) }}<template v-if="readMins > 0"> · ~{{ readMins }} 分钟</template>
      </span>
      <button v-if="isMd" class="sb-btn" title="点击切换源码 / 分屏 / 预览模式" @click="editor.cycleMode()">
        {{ modeLabel }}
      </button>
      <span v-if="editor.isOpen && !isMd && langLabel" class="sb-item">{{ langLabel }}</span>
      <span v-if="editor.isOpen && !isMd" class="sb-item sb-faint">{{ editor.indentLabel }}</span>
      <button
        v-if="editor.isOpen && !isMd"
        class="sb-btn"
        :class="editor.codeWordWrap ? 'sb-pred-on' : 'sb-faint'"
        title="点击切换代码自动折行（适合查看长连接串/长 SQL）"
        @click="toggleWrap"
      >
        {{ editor.codeWordWrap ? "折行" : "不折行" }}
      </button>
      <button
        v-if="editor.isOpen && !isMd"
        class="sb-btn sb-faint"
        title="点击切换当前文件换行符 (LF ↔ CRLF)"
        @click="switchLineEnding"
      >
        {{ editor.lineEnding }}
      </button>
      <span v-if="editor.isOpen && !isMd" class="sb-item sb-faint">UTF-8</span>

      <!-- AI 行内代码预测开关（代码语境且已配置 AI 时展示） -->
      <button
        v-if="ui.context === 'dev' && aiConfigured"
        class="sb-btn"
        :class="{ 'sb-pred-on': settings.data.ai_code_predict, 'sb-pred-busy': predictBusy }"
        title="点击开关人工改代码行内预测（Tab 采纳 · Alt+\ 手动触发）"
        @click="togglePredict"
      >
        <Icon name="zap" :size="11" />
        <span>{{ predictBusy ? "预测中…" : settings.data.ai_code_predict ? "预测: 开" : "预测: 关" }}</span>
      </button>

      <!-- AI 引擎状态胶囊：点击直达 设置 → AI -->
      <button
        class="sb-btn sb-ai"
        :class="{ 'is-ready': aiConfigured }"
        title="点击配置 OpenAI / Anthropic / 本地模型与 AI CLI"
        @click="ui.openSettings('ai')"
      >
        <span class="sb-dot" :class="{ 'is-on': aiConfigured }" />
        <span>{{ aiStatusLabel }}</span>
      </button>

      <span class="sb-item sb-ver" :title="`EasyIDE v${APP_VERSION} ${BUILD_ID}`">
        v{{ APP_VERSION }}
      </span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { useEditorStore } from "../../stores/editor";
import { useNotesIndexStore } from "../../stores/notesIndex";
import { useSyncStore } from "../../stores/sync";
import { useVaultStore } from "../../stores/vault";
import { useUiStore } from "../../stores/ui";
import { useSettingsStore } from "../../stores/settings";
import { useConsoleStore } from "../../stores/console";
import { isMarkdown } from "../../lib/filetypes";
import { APP_VERSION, BUILD_ID } from "../../build";
import { t, tf } from "../../i18n";

const editor = useEditorStore();
const indexStore = useNotesIndexStore();
const sync = useSyncStore();
const vault = useVaultStore();
const ui = useUiStore();
const settings = useSettingsStore();
const consoleStore = useConsoleStore();
const backlinkCount = ref(0);
const bmCount = ref(0);
const predictBusy = ref(false);
const isMd = computed(() => !!editor.activePath && isMarkdown(editor.activePath));

function refreshBookmarksCount() {
  if (!vault.root) {
    bmCount.value = 0;
    return;
  }
  try {
    const arr = JSON.parse(localStorage.getItem(`easyide.bookmarks:${vault.root}`) || "[]");
    bmCount.value = Array.isArray(arr) ? arr.length : 0;
  } catch {
    bmCount.value = 0;
  }
}

function switchLineEnding() {
  const next = editor.toggleLineEnding();
  if (next) ui.notify(`已切换当前文件换行符为 ${next}`, "info");
}

function toggleWrap() {
  editor.toggleCodeWordWrap();
  ui.notify(editor.codeWordWrap ? "已开启代码自动折行" : "已关闭代码自动折行", "info");
}

function openProblems() {
  ui.consoleVisible = true;
  ui.consoleTab = "problems";
}

function togglePredict() {
  settings.data.ai_code_predict = !settings.data.ai_code_predict;
  void settings.persist();
}

function onPredictBusy(e: Event) {
  predictBusy.value = !!(e as CustomEvent<boolean>).detail;
}

const readMins = computed(() => {
  const n = editor.wordCount;
  return n >= 200 ? Math.max(1, Math.round(n / 350)) : 0;
});

const modeLabel = computed(
  () =>
    ({ source: t("sb.source"), preview: t("sb.preview"), split: t("sb.split") })[
      editor.mode
    ] || "",
);

const LANG_NAMES: Record<string, string> = {
  java: "Java", kt: "Kotlin", ts: "TypeScript", tsx: "TSX", js: "JavaScript", jsx: "JSX",
  vue: "Vue", rs: "Rust", py: "Python", go: "Go", sql: "SQL", xml: "XML", html: "HTML",
  css: "CSS", scss: "SCSS", json: "JSON", yml: "YAML", yaml: "YAML", toml: "TOML",
  properties: "Properties", sh: "Shell", cmd: "Batch", bat: "Batch", c: "C", cpp: "C++",
};

const langLabel = computed(() => {
  const ext = editor.activePath.split(".").pop()?.toLowerCase() ?? "";
  return LANG_NAMES[ext] ?? (ext ? ext.toUpperCase() : "");
});

const aiConfigured = computed(
  () => settings.data.local_llm_enabled || !!settings.data.ai_api_key.trim(),
);

const aiStatusLabel = computed(() => {
  if (settings.data.local_llm_enabled) {
    return `本地 · ${settings.data.local_llm_model || "Ollama"}`;
  }
  if (!settings.data.ai_api_key.trim()) return "配置 AI";
  const prefix = settings.data.ai_provider === "anthropic" ? "Anthropic" : "OpenAI";
  const m = settings.data.ai_model.trim();
  const shortM = m.length > 18 ? m.slice(0, 18) + "…" : m;
  return shortM ? `${prefix} · ${shortM}` : prefix;
});

/** 版本控制状态（V3：Git/SVN 统一显示） */
const vcsLabel = computed(() => {
  const b = vault.vcsBranch;
  const r = vault.vcsRevision;
  if (vault.vcsKind === "svn") return `svn ${b || ""}${b && r ? "@" : ""}${r || ""}`.trim();
  return b || r || "";
});

// ---- 内联跳行 ----
const jumpingLine = ref(false);
const gotoVal = ref("");
const gotoInput = ref<HTMLInputElement>();

function startGoto() {
  gotoVal.value = String(editor.cursorLine);
  jumpingLine.value = true;
  void nextTick(() => {
    gotoInput.value?.focus();
    gotoInput.value?.select();
  });
}

function confirmGoto() {
  const raw = gotoVal.value.trim();
  jumpingLine.value = false;
  const parts = raw.split(/[:：,，]/);
  const line = parseInt(parts[0] ?? "", 10);
  const col = parts[1] ? parseInt(parts[1], 10) : undefined;
  if (!Number.isNaN(line) && line >= 1) {
    window.dispatchEvent(
      new CustomEvent("emd-goto-line", {
        detail: col && !Number.isNaN(col) && col >= 1 ? { line: line - 1, col } : line - 1,
      }),
    );
  }
}

function openVcs() {
  ui.leftTab = "vcs";
  ui.leftVisible = true;
}

function openBacklinks() {
  ui.rightVisible = true;
  ui.setRightTab("backlinks");
}

let unsubIndex: (() => void) | null = null;
let blTimer: ReturnType<typeof setTimeout> | null = null;

async function refreshBacklinks() {
  if (ui.context !== "note" || !editor.activePath || !isMarkdown(editor.activePath)) {
    backlinkCount.value = 0;
    return;
  }
  const target = editor.activePath;
  try {
    const list = await indexStore.backlinksOf(target);
    if (editor.activePath === target && ui.context === "note") {
      backlinkCount.value = list.length;
    }
  } catch {
    backlinkCount.value = 0;
  }
}

function scheduleBacklinks() {
  if (blTimer) clearTimeout(blTimer);
  blTimer = setTimeout(() => {
    blTimer = null;
    void refreshBacklinks();
  }, 200);
}

watch([() => editor.activePath, () => ui.context], () => {
  void refreshBacklinks();
});
watch(() => vault.root, refreshBookmarksCount, { immediate: true });

function onOpenGotoLine() {
  if (editor.isOpen && ui.view === "editor") {
    startGoto();
  }
}

onMounted(() => {
  void refreshBacklinks();
  refreshBookmarksCount();
  window.addEventListener("emd-predict-busy", onPredictBusy);
  window.addEventListener("emd-open-goto-line", onOpenGotoLine);
  window.addEventListener("emd-bookmarks-changed", refreshBookmarksCount);
  unsubIndex = indexStore.$subscribe(() => {
    scheduleBacklinks();
  });
});

onUnmounted(() => {
  if (blTimer) clearTimeout(blTimer);
  window.removeEventListener("emd-predict-busy", onPredictBusy);
  window.removeEventListener("emd-open-goto-line", onOpenGotoLine);
  window.removeEventListener("emd-bookmarks-changed", refreshBookmarksCount);
  unsubIndex?.();
});
</script>

<style scoped>
.statusbar {
  height: var(--statusbar-height);
  display: flex;
  align-items: center;
  justify-content: space-between;
  background: var(--background-secondary);
  border-top: 1px solid var(--background-modifier-border);
  padding: 0 8px;
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  flex-shrink: 0;
  user-select: none;
}
.sb-left,
.sb-right {
  display: flex;
  gap: 8px;
  align-items: center;
  min-width: 0;
}
.sb-item,
.sb-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
}
.sb-btn {
  height: 18px;
  padding: 0 5px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.sb-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.sb-btn:active {
  transform: scale(0.96);
}
.sb-sync {
  color: var(--text-accent);
}
.sb-sync-err {
  color: var(--text-error);
  cursor: help;
}
.sb-dirty {
  color: var(--text-warning);
}
.sb-prob {
  color: var(--text-error);
}
.sb-branch {
  color: var(--interactive-accent);
}
.sb-busy {
  color: var(--text-accent);
}
.sb-dots {
  display: inline-flex;
  gap: 2px;
  align-items: center;
}
.sb-dots i {
  width: 3px;
  height: 3px;
  border-radius: 50%;
  background: currentColor;
  animation: sb-pulse 1s infinite ease-in-out;
}
.sb-dots i:nth-child(2) {
  animation-delay: 0.16s;
}
.sb-dots i:nth-child(3) {
  animation-delay: 0.32s;
}
@keyframes sb-pulse {
  0%, 80%, 100% {
    opacity: 0.25;
  }
  40% {
    opacity: 1;
  }
}
.sb-faint {
  color: var(--text-faint);
}
.sb-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--text-faint);
  opacity: 0.5;
}
.sb-dot.is-on {
  background: var(--text-success);
  opacity: 1;
}
.sb-ai.is-ready {
  color: var(--text-normal);
}
.sb-pred-on {
  color: var(--text-accent);
}
.sb-pred-busy {
  opacity: 0.85;
}
.sb-goto {
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.sb-goto-in {
  width: 48px;
  height: 18px;
  padding: 0 4px;
  border: 1px solid var(--interactive-accent);
  border-radius: var(--radius-s);
  background: var(--background-primary);
  color: var(--text-normal);
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
}
.sb-ver {
  color: var(--text-faint);
  font-size: 10px;
  user-select: text;
}
@media (hover: none) {
  .sb-btn:active {
    transform: none;
  }
}
</style>
