<template>
  <div class="outline-panel">
    <div class="emd-panel-header">
      <span>{{ t("ol.title") }}</span>
      <button
        v-if="editor.isOpen"
        class="ol-pop-btn"
        title="弹出悬浮结构速跳 (Ctrl+F12)"
        @click="ui.structureOpen = true"
      >
        <Icon name="maximize-2" :size="11" />
      </button>
    </div>

    <!-- 快捷筛选栏 -->
    <div v-if="editor.isOpen" class="ol-filter-bar">
      <input
        v-model="filterText"
        type="text"
        class="ol-filter-in"
        placeholder="筛选大纲符号…"
      />
      <div v-if="!isMd" class="ol-pills">
        <button class="ol-pill" :class="{ 'is-on': kindMode === 'all' }" @click="kindMode = 'all'">全</button>
        <button class="ol-pill" :class="{ 'is-on': kindMode === 'method' }" @click="kindMode = 'method'">法</button>
        <button class="ol-pill" :class="{ 'is-on': kindMode === 'field' }" @click="kindMode = 'field'">段</button>
      </div>
    </div>

    <div class="ol-list">
      <!-- markdown：标题大纲 -->
      <template v-if="isMd">
        <div
          v-for="(h, i) in filteredHeadings"
          :key="i"
          class="emd-tree-item"
          :class="{ 'is-active': h.line + 1 === activeHeadingLine }"
          :style="{ paddingLeft: 6 + (h.level - 1) * 12 + 'px' }"
          @click="gotoHeading(h)"
        >
          <span class="ol-text">{{ h.text || t("ol.emptyHeading") }}</span>
        </div>
        <div v-if="filteredHeadings.length === 0" class="ol-empty">{{ t("ol.empty") }}</div>
      </template>

      <!-- 代码：符号大纲（高亮当前光标所属符号） -->
      <template v-else>
        <div
          v-for="(s, i) in filteredSymbols"
          :key="i"
          class="emd-tree-item ol-sym"
          :class="{ 'is-active': s.line === activeSymLine }"
          :style="{ paddingLeft: 6 + (s.container ? 1 : 0) * 14 + 'px' }"
          @click="gotoLine(s.line - 1)"
        >
          <span class="ol-kind" :class="'k-' + s.kind">{{ kindLabel(s.kind) }}</span>
          <span class="ol-text">{{ s.name }}</span>
          <span class="ol-ln">{{ s.line }}</span>
        </div>
        <div v-if="filteredSymbols.length === 0" class="ol-empty">{{ t("ol.emptyCode") }}</div>
      </template>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from "vue";
import Icon from "../common/Icon.vue";
import { useEditorStore } from "../../stores/editor";
import { useUiStore } from "../../stores/ui";
import { parseHeadings } from "../../lib/markdown/renderer";
import { isMarkdown } from "../../lib/filetypes";
import { api } from "../../ipc/tauri";
import type { CodeSymbol } from "../../types";
import { t } from "../../i18n";

const editor = useEditorStore();
const ui = useUiStore();
const filterText = ref("");
const kindMode = ref<"all" | "method" | "field">("all");

const isMd = computed(() => isMarkdown(editor.activePath));
const headings = computed(() =>
  editor.activePath ? parseHeadings(editor.content) : [],
);

const filteredHeadings = computed(() => {
  const q = filterText.value.trim().toLowerCase();
  if (!q) return headings.value;
  return headings.value.filter((h) => h.text.toLowerCase().includes(q));
});

const symbols = ref<CodeSymbol[]>([]);
let symTimer: ReturnType<typeof setTimeout> | null = null;
let symSeq = 0;

watch(
  () => [editor.activePath, editor.savedContent] as const,
  () => {
    if (symTimer) clearTimeout(symTimer);
    symTimer = setTimeout(async () => {
      const path = editor.activePath;
      if (!path || isMarkdown(path)) {
        symbols.value = [];
        return;
      }
      const token = ++symSeq;
      try {
        const list = await api.codeFileSymbols(path);
        if (token === symSeq) symbols.value = list;
      } catch {
        if (token === symSeq) symbols.value = [];
      }
    }, 250);
  },
  { immediate: true },
);

const filteredSymbols = computed(() => {
  const q = filterText.value.trim().toLowerCase();
  return symbols.value.filter((s) => {
    if (kindMode.value === "method" && !["method", "function", "class", "interface"].includes(s.kind)) {
      return false;
    }
    if (kindMode.value === "field" && s.kind !== "field") return false;
    return !q || s.name.toLowerCase().includes(q);
  });
});

const activeSymLine = computed(() => {
  const cur = editor.cursorLine;
  let best = -1;
  for (const s of symbols.value) {
    if (s.line <= cur && s.line > best) best = s.line;
  }
  return best;
});

const activeHeadingLine = computed(() => {
  const cur = editor.cursorLine;
  let best = -1;
  for (const h of headings.value) {
    if (h.line + 1 <= cur && h.line + 1 > best) best = h.line + 1;
  }
  return best;
});

onUnmounted(() => {
  if (symTimer) clearTimeout(symTimer);
  symSeq++;
});

function kindLabel(kind: string): string {
  const map: Record<string, string> = {
    class: "C",
    interface: "I",
    enum: "E",
    record: "R",
    method: "M",
    function: "F",
    field: "A",
  };
  return map[kind] ?? "?";
}

function gotoHeading(h: { text: string; line: number }) {
  if (editor.mode === "preview") {
    window.dispatchEvent(new CustomEvent("emd-scroll-heading", { detail: h.text }));
  } else {
    gotoLine(h.line);
  }
}

function gotoLine(line: number) {
  if (editor.activePath) {
    void import("../../lib/gotoDef").then((m) =>
      m.recordNavLocation(editor.activePath, editor.cursorLine),
    );
  }
  window.dispatchEvent(new CustomEvent("emd-goto-line", { detail: line }));
}
</script>

<style scoped>
.outline-panel {
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.ol-pop-btn {
  width: 20px;
  height: 20px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
}
.ol-pop-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ol-filter-bar {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 5px 6px;
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.ol-filter-in {
  flex: 1;
  min-width: 0;
  height: 23px;
  padding: 0 7px;
  font-size: var(--font-ui-smaller);
}
.ol-pills {
  display: inline-flex;
  gap: 2px;
}
.ol-pill {
  height: 22px;
  padding: 0 6px;
  border-radius: var(--radius-s);
  font-size: 11px;
  color: var(--text-muted);
}
.ol-pill:hover {
  background: var(--background-modifier-hover);
}
.ol-pill.is-on {
  background: var(--interactive-accent-hover-alt);
  color: var(--interactive-accent);
  font-weight: 600;
}
.ol-list {
  flex: 1;
  overflow-y: auto;
  padding: 2px 6px;
}
.ol-text {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--font-ui-size);
}
.ol-ln {
  flex-shrink: 0;
  font-family: var(--font-mono);
  font-size: 10px;
  color: var(--text-faint);
}
.ol-sym {
  gap: 6px;
}
.ol-kind {
  flex-shrink: 0;
  width: 17px;
  height: 17px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  font-size: 10px;
  font-weight: 700;
  background: var(--background-modifier-hover);
  color: var(--text-muted);
}
.ol-kind.k-class,
.ol-kind.k-interface,
.ol-kind.k-enum,
.ol-kind.k-record {
  background: var(--interactive-accent-hover-alt);
  color: var(--interactive-accent);
}
.ol-kind.k-method,
.ol-kind.k-function {
  background: var(--tag-background);
  color: var(--tag-color);
}
.ol-empty {
  color: var(--text-faint);
  text-align: center;
  padding: 24px 8px;
  font-size: var(--font-ui-smaller);
}
</style>
