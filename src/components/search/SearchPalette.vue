<template>
  <transition name="emd-fade">
    <div v-if="ui.searchOpen" class="emd-modal-bg" @click.self="close">
      <div class="emd-modal sp-modal" role="dialog" aria-modal="true" :aria-label="placeholder">
        <div class="sp-tabs" role="tablist">
          <button
            v-for="(m, idx) in modeTabs"
            :key="m.key"
            class="sp-tab"
            role="tab"
            :aria-selected="mode === m.key"
            :class="{ 'is-active': mode === m.key }"
            :title="`${m.label}（Tab 循环切换 / Alt+${idx + 1}）`"
            @click="switchMode(m.key)"
          >
            {{ m.label }}
          </button>
          <span v-if="searched && hitCount > 0" class="sp-tab-cnt">{{ hitCount }} 条</span>
        </div>

        <div class="sp-input-wrap">
          <Icon name="search" :size="14" class="sp-input-ico" />
          <input
            ref="inputRef"
            v-model="query"
            type="text"
            class="sp-input"
            role="combobox"
            aria-autocomplete="list"
            :aria-expanded="hitCount > 0"
            :aria-activedescendant="activeId"
            :placeholder="placeholder"
            @keydown.down.prevent="move(1)"
            @keydown.up.prevent="move(-1)"
            @keydown.tab.prevent="cycleMode($event.shiftKey ? -1 : 1)"
            @keydown.enter="chooseSelected"
            @keydown.esc="close"
          />
          <button
            v-if="query"
            type="button"
            class="sp-clear"
            title="清空关键字"
            aria-label="清空关键字"
            @click="clearQuery"
          >
            <Icon name="x" :size="13" />
          </button>
        </div>

        <div class="sp-results">
          <!-- 文件（Ctrl+P） -->
          <template v-if="mode === 'file'">
            <div
              v-for="(h, i) in fileHits"
              :key="h.path"
              :id="`sp-r-${i}`"
              class="sp-item"
              :class="{ 'is-selected': i === selected }"
              @mousemove="selected = i"
              @click="openAt(h.path)"
            >
              <Icon :name="iconForFile(h.path)" :size="14" />
              <span class="sp-title">{{ h.name }}</span>
              <span class="sp-sub">{{ h.path }}</span>
            </div>
          </template>

          <!-- 类 / 符号（Ctrl+N / Ctrl+Shift+Alt+N） -->
          <template v-else-if="mode === 'class' || mode === 'symbol'">
            <div
              v-for="(h, i) in symbolHits"
              :key="h.path + h.name + h.line"
              :id="`sp-r-${i}`"
              class="sp-item"
              :class="{ 'is-selected': i === selected }"
              @mousemove="selected = i"
              @click="openAt(h.path, h.line)"
            >
              <span class="sp-kind" :class="'k-' + h.kind">{{ kindLabel(h.kind) }}</span>
              <span class="sp-title">{{ h.name }}</span>
              <span class="sp-sub">
                {{ h.container ? h.container + " · " : "" }}{{ h.path }}:{{ h.line }}
              </span>
            </div>
          </template>

          <!-- 全文（双击 Shift / Ctrl+Shift+F） -->
          <template v-else>
            <div
              v-for="(h, i) in textHits"
              :key="h.path + ':' + h.line_no"
              :id="`sp-r-${i}`"
              class="sp-item sp-item-content"
              :class="{ 'is-selected': i === selected }"
              @mousemove="selected = i"
              @click="openAt(h.path, h.line_no)"
            >
              <div class="sp-line1">
                <Icon :name="iconForFile(h.path)" :size="14" />
                <span class="sp-title">{{ fileNameOf(h.path) }}</span>
                <span class="sp-ln">:{{ h.line_no }}</span>
                <span v-if="dirOf(h.path)" class="sp-sub">{{ dirOf(h.path) }}</span>
              </div>
              <div class="sp-text" :class="{ 'is-comment': isCommentLine(h.text, h.path) }" v-html="highlight(h.text)" />
            </div>
          </template>

          <div v-if="loading" class="sp-empty">
            <span class="sp-dots"><i /><i /><i /></span>
          </div>
          <div v-else-if="error" class="sp-empty is-error">{{ t("sp.failed") }}</div>
          <div v-else-if="searched && hitCount === 0" class="sp-empty">
            {{ t("sp.none") }}
          </div>
          <div v-else-if="!searched" class="sp-empty">{{ hint }}</div>
        </div>

        <div class="sp-foot">
          <span>Tab 切换标签（保留关键词）</span>
          <span>↑↓ 选择 · Enter 打开 · Esc 关闭</span>
        </div>
      </div>
    </div>
  </transition>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import Icon from "../common/Icon.vue";
import { useUiStore } from "../../stores/ui";
import { useEditorStore } from "../../stores/editor";
import { iconForFile } from "../../lib/filetypes";
import { isCommentLine } from "../../lib/commentLine";
import { t } from "../../i18n";
import { api } from "../../ipc/tauri";
import type { CodeFileHit, SymbolHit, TextHit } from "../../types";

type PaletteMode = "file" | "class" | "symbol" | "content";

const MODE_ORDER: PaletteMode[] = ["file", "class", "symbol", "content"];

const ui = useUiStore();
const editor = useEditorStore();
const query = ref("");
const mode = ref<PaletteMode>("file");
const selected = ref(0);
const searched = ref(false);
const loading = ref(false);
const error = ref("");
const inputRef = ref<HTMLInputElement>();
/** 键盘高亮项的 DOM id，配合输入框的 aria-activedescendant（读屏可达） */
const activeId = computed(() => (hitCount.value ? `sp-r-${selected.value}` : ""));

const fileHits = ref<CodeFileHit[]>([]);
const symbolHits = ref<SymbolHit[]>([]);
const textHits = ref<TextHit[]>([]);

let timer: ReturnType<typeof setTimeout> | null = null;
let seq = 0; // 防乱序：慢请求返回时丢弃

const modeTabs = computed(() => [
  { key: "file" as const, label: t("sp.file") },
  { key: "class" as const, label: t("sp.class") },
  { key: "symbol" as const, label: t("sp.symbol") },
  { key: "content" as const, label: t("sp.content") },
]);

const hitCount = computed(() =>
  mode.value === "file"
    ? fileHits.value.length
    : mode.value === "content"
      ? textHits.value.length
      : symbolHits.value.length,
);

const placeholder = computed(() =>
  mode.value === "file"
    ? t("sp.filePh")
    : mode.value === "class"
      ? t("sp.classPh")
      : mode.value === "symbol"
        ? t("sp.symbolPh")
        : t("sp.contentPh"),
);

const hint = computed(() =>
  mode.value === "file"
    ? t("sp.fileHint")
    : mode.value === "class"
      ? t("sp.classHint")
      : mode.value === "symbol"
        ? t("sp.symbolHint")
        : t("sp.contentHint"),
);

function kindLabel(kind: string): string {
  const map: Record<string, string> = {
    class: "C",
    interface: "I",
    enum: "E",
    record: "R",
    method: "M",
    function: "F",
    field: "P",
  };
  return map[kind] ?? kind.slice(0, 1).toUpperCase();
}

function fileNameOf(path: string): string {
  return path.split("/").pop() || path;
}

function dirOf(path: string): string {
  const idx = path.lastIndexOf("/");
  return idx > 0 ? path.slice(0, idx) : "";
}

watch(query, (q) => {
  if (timer) clearTimeout(timer);
  timer = setTimeout(() => void doSearch(q), 140);
});

// 切换页签时保留输入关键字，并立刻在新页签下重新检索（仿 IDEA Search Everywhere）
watch(mode, () => {
  if (timer) {
    clearTimeout(timer);
    timer = null;
  }
  selected.value = 0;
  searched.value = false;
  error.value = "";
  fileHits.value = [];
  symbolHits.value = [];
  textHits.value = [];
  if (ui.searchOpen && query.value.trim()) {
    void doSearch(query.value);
  }
});

async function doSearch(q: string) {
  selected.value = 0;
  const token = ++seq;
  if (!q.trim()) {
    searched.value = false;
    loading.value = false;
    error.value = "";
    fileHits.value = [];
    symbolHits.value = [];
    textHits.value = [];
    return;
  }
  loading.value = true;
  error.value = "";
  try {
    if (mode.value === "file") {
      const hits = await api.codeFileSearch(q, 50);
      if (token === seq) fileHits.value = hits;
    } else if (mode.value === "class") {
      const hits = await api.codeSymbolSearch(q, ["class", "interface", "enum", "record"], 50);
      if (token === seq) symbolHits.value = hits;
    } else if (mode.value === "symbol") {
      const hits = await api.codeSymbolSearch(q, null, 50);
      if (token === seq) symbolHits.value = hits;
    } else {
      const hits = await api.codeTextSearch(q, false, 300);
      if (token === seq) textHits.value = hits;
    }
  } catch (e) {
    if (token === seq) error.value = String(e);
    return;
  } finally {
    if (token === seq) loading.value = false;
  }
  if (token === seq) searched.value = true;
}

/** 把命中词在原始文本中分段转义高亮 */
function highlight(line: string): string {
  const q = query.value.trim();
  if (!q) return escapeHtml(line);
  const re = new RegExp(q.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "gi");
  let out = "";
  let last = 0;
  let m: RegExpExecArray | null;
  while ((m = re.exec(line)) !== null) {
    if (m[0].length === 0) {
      re.lastIndex++;
      continue;
    }
    out += escapeHtml(line.slice(last, m.index));
    out += `<mark class="sp-hl">${escapeHtml(m[0])}</mark>`;
    last = m.index + m[0].length;
  }
  out += escapeHtml(line.slice(last));
  return out;
}

function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

function switchMode(m: PaletteMode) {
  mode.value = m;
  void nextTick(() => inputRef.value?.focus());
}

function cycleMode(step: number) {
  const idx = MODE_ORDER.indexOf(mode.value);
  const next = MODE_ORDER[(idx + step + MODE_ORDER.length) % MODE_ORDER.length];
  switchMode(next);
}

function clearQuery() {
  query.value = "";
  void nextTick(() => inputRef.value?.focus());
}

function move(delta: number) {
  const n = hitCount.value;
  if (!n) return;
  selected.value = (selected.value + delta + n) % n;
  void nextTick(() => {
    document.getElementById(`sp-r-${selected.value}`)?.scrollIntoView({ block: "nearest" });
  });
}

async function chooseSelected() {
  if (mode.value === "file") {
    const h = fileHits.value[selected.value];
    if (h) await openAt(h.path);
  } else if (mode.value === "content") {
    const h = textHits.value[selected.value];
    if (h) await openAt(h.path, h.line_no);
  } else {
    const h = symbolHits.value[selected.value];
    if (h) await openAt(h.path, h.line);
  }
}

/** 打开文件并定位（line 为 1 基；editor 跳转用 0 基），同时写入导航历史以便 Alt+← 返回 */
async function openAt(path: string, line?: number) {
  if (editor.activePath) {
    void import("../../lib/gotoDef").then((m) =>
      m.recordNavLocation(editor.activePath, editor.cursorLine),
    );
  }
  close();
  await editor.openNote(path, line !== undefined ? { line: line - 1 } : null);
  ui.view = "editor";
}

function close() {
  ui.searchOpen = false;
}

function onGlobalKey(e: KeyboardEvent) {
  if (!ui.searchOpen) return;
  if (e.key === "Escape") {
    e.preventDefault();
    close();
    return;
  }
  if (e.altKey && /^[1-4]$/.test(e.key)) {
    e.preventDefault();
    switchMode(MODE_ORDER[Number(e.key) - 1]);
  }
}

watch(
  () => [ui.searchOpen, ui.searchMode] as const,
  ([open, targetMode]) => {
    if (!open) return;
    const changed = mode.value !== targetMode;
    mode.value = targetMode;
    selected.value = 0;
    if (!changed && query.value.trim() && hitCount.value === 0) {
      void doSearch(query.value);
    }
    void nextTick(() => {
      inputRef.value?.focus();
      inputRef.value?.select();
    });
  },
  { immediate: true },
);

onMounted(() => {
  window.addEventListener("keydown", onGlobalKey);
});

onUnmounted(() => {
  if (timer) clearTimeout(timer);
  window.removeEventListener("keydown", onGlobalKey);
});
</script>

<style scoped>
.sp-modal {
  width: 640px;
  max-width: 92vw;
  margin-top: -15vh;
}
.sp-tabs {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 10px 12px 0;
}
.sp-tab {
  padding: 5px 12px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.sp-tab:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.sp-tab:active {
  transform: scale(0.96);
}
.sp-tab.is-active {
  background: var(--background-modifier-active-hover);
  color: var(--text-normal);
  font-weight: 500;
}
.sp-tab-cnt {
  margin-left: auto;
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
}
.sp-input-wrap {
  position: relative;
  display: flex;
  align-items: center;
  margin: 10px 12px;
}
.sp-input-ico {
  position: absolute;
  left: 10px;
  color: var(--text-faint);
  pointer-events: none;
}
.sp-input {
  width: 100%;
  padding-left: 30px;
  padding-right: 28px;
}
.sp-clear {
  position: absolute;
  right: 6px;
  width: 22px;
  height: 22px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-faint);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.sp-clear:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.sp-clear:active {
  transform: scale(0.94);
}
.sp-results {
  flex: 1;
  overflow-y: auto;
  padding: 4px 8px 10px;
  min-height: 120px;
  max-height: 50vh;
}
.sp-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 10px;
  border-radius: var(--radius-s);
  cursor: pointer;
}
.sp-item.is-selected {
  background: var(--background-modifier-active-hover);
}
.sp-item-content {
  flex-direction: column;
  align-items: stretch;
  gap: 3px;
}
.sp-line1 {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.sp-title {
  color: var(--text-normal);
  white-space: nowrap;
}
.sp-sub,
.sp-ln {
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.sp-sub {
  flex: 1;
}
.sp-text {
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  padding-left: 22px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--font-mono);
}
.sp-text.is-comment {
  background: var(--background-modifier-hover);
  border-radius: 3px;
  margin-left: 22px;
  padding-left: 4px;
  color: var(--text-faint);
  font-style: italic;
}
.sp-empty {
  color: var(--text-faint);
  text-align: center;
  padding: 24px 8px;
}
.sp-empty.is-error {
  color: var(--text-error);
}
.sp-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 6px 12px;
  border-top: 1px solid var(--background-modifier-border);
  color: var(--text-faint);
  font-size: 11px;
}
:deep(.sp-hl) {
  background: var(--interactive-accent-hover-alt);
  color: var(--text-normal);
  border-radius: 2px;
}
.sp-dots {
  display: inline-flex;
  gap: 4px;
  align-items: center;
}
.sp-dots i {
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background: var(--text-faint);
  animation: sp-dot-pulse var(--anim-loop) infinite;
}
.sp-dots i:nth-child(2) {
  animation-delay: 0.15s;
}
.sp-dots i:nth-child(3) {
  animation-delay: 0.3s;
}
@keyframes sp-dot-pulse {
  0%,
  60%,
  100% {
    opacity: 0.25;
  }
  30% {
    opacity: 1;
  }
}
.sp-kind {
  flex-shrink: 0;
  width: 18px;
  height: 18px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  font-size: 11px;
  font-weight: 700;
  background: var(--background-modifier-hover);
  color: var(--text-muted);
}
.sp-kind.k-class,
.sp-kind.k-interface,
.sp-kind.k-enum,
.sp-kind.k-record {
  background: var(--interactive-accent-hover-alt);
  color: var(--interactive-accent);
}
.sp-kind.k-method,
.sp-kind.k-function {
  background: var(--tag-background);
  color: var(--tag-color);
}
@media (hover: none) {
  .sp-tab:active,
  .sp-clear:active {
    transform: none;
  }
}
</style>
