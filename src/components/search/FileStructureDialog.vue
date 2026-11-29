<template>
  <transition name="emd-fade">
    <div v-if="ui.structureOpen" class="emd-modal-bg" @click.self="close">
      <div class="emd-modal fs-modal" role="dialog" aria-modal="true" aria-label="文件结构">
        <div class="fs-head">
          <div class="fs-title">
            <Icon :name="iconForFile(editor.activePath)" :size="14" />
            <span>{{ fileName }}</span>
            <span class="fs-sub">文件结构</span>
          </div>
          <div v-if="!isMd" class="fs-filters">
            <button
              v-for="f in kindFilters"
              :key="f.key"
              class="fs-pill"
              :class="{ 'is-on': kindFilter === f.key }"
              @click="kindFilter = f.key; inputRef?.focus()"
            >
              {{ f.label }}
            </button>
          </div>
        </div>

        <div class="fs-search-wrap">
          <Icon name="search" :size="13" class="fs-search-ico" />
          <input
            ref="inputRef"
            v-model="query"
            type="text"
            class="fs-search"
            placeholder="输入方法 / 字段 / 类名（支持驼峰首字母，如 fbu 匹配 findByUser）…"
            @keydown.down.prevent="move(1)"
            @keydown.up.prevent="move(-1)"
            @keydown.enter.prevent="chooseSelected"
            @keydown.esc.prevent="close"
          />
          <span v-if="filtered.length" class="fs-cnt">{{ filtered.length }}</span>
        </div>

        <div class="fs-list">
          <button
            v-for="(item, i) in filtered"
            :key="item.name + ':' + item.line + ':' + i"
            :id="`fs-r-${i}`"
            class="fs-row"
            :class="{
              'is-selected': i === selected,
              'is-current': item.line === currentSymLine,
            }"
            :style="{ paddingLeft: 10 + item.indent * 16 + 'px' }"
            @mousemove="selected = i"
            @click="jumpTo(item.line)"
          >
            <span class="fs-kind" :class="'k-' + item.kind">{{ kindBadge(item.kind) }}</span>
            <span class="fs-name">{{ item.name }}</span>
            <span v-if="item.container" class="fs-ct">{{ item.container }}</span>
            <span class="fs-ln">:{{ item.line }}</span>
          </button>
          <div v-if="loading" class="fs-empty">解析中…</div>
          <div v-else-if="filtered.length === 0" class="fs-empty">
            {{ query ? "没有匹配的符号" : "当前文件未识别到结构符号" }}
          </div>
        </div>

        <div class="fs-foot">
          <span>支持实时缓冲与驼峰简写检索</span>
          <span>↑↓ 选择 · Enter 跳转 · Esc 关闭</span>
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
import { iconForFile, isMarkdown } from "../../lib/filetypes";
import { parseHeadings } from "../../lib/markdown/renderer";
import { api } from "../../ipc/tauri";

interface StructItem {
  name: string;
  kind: string;
  /** 1 基行号 */
  line: number;
  container: string | null;
  indent: number;
}

const ui = useUiStore();
const editor = useEditorStore();
const inputRef = ref<HTMLInputElement>();
const query = ref("");
const kindFilter = ref<"all" | "type" | "method" | "field">("all");
const items = ref<StructItem[]>([]);
const selected = ref(0);
const loading = ref(false);

const isMd = computed(() => isMarkdown(editor.activePath));
const fileName = computed(() => editor.activePath.split("/").pop() || "未打开文件");

const kindFilters = [
  { key: "all" as const, label: "全部" },
  { key: "type" as const, label: "类型" },
  { key: "method" as const, label: "方法" },
  { key: "field" as const, label: "字段" },
];

/** 驼峰首字母 / 子序列模糊匹配：如 fbu -> findByUserId */
function camelMatch(text: string, q: string): number {
  const lowText = text.toLowerCase();
  const lowQ = q.toLowerCase();
  if (lowText === lowQ) return 1000;
  if (lowText.startsWith(lowQ)) return 800;
  if (lowText.includes(lowQ)) return 500;
  // 子序列匹配，命中的大写字母加权
  let qi = 0;
  let score = 0;
  for (let i = 0; i < text.length && qi < lowQ.length; i++) {
    if (lowText[i] === lowQ[qi]) {
      const isBound = i === 0 || (text[i] >= "A" && text[i] <= "Z") || text[i - 1] === "_";
      score += isBound ? 30 : 10;
      qi++;
    }
  }
  return qi === lowQ.length ? score : 0;
}

function matchKind(kind: string): boolean {
  if (kindFilter.value === "all") return true;
  if (kindFilter.value === "type") return ["class", "interface", "enum", "record"].includes(kind);
  if (kindFilter.value === "method") return ["method", "function"].includes(kind);
  return kind === "field" || kind === "variable";
}

const currentSymLine = computed(() => {
  const cur = editor.cursorLine;
  let best = -1;
  for (const it of items.value) {
    if (it.line <= cur && it.line > best) best = it.line;
  }
  return best;
});

const filtered = computed(() => {
  const q = query.value.trim();
  const list = items.value.filter((it) => matchKind(it.kind));
  if (!q) return list;
  return list
    .map((it) => ({ it, s: camelMatch(it.name, q) }))
    .filter((x) => x.s > 0)
    .sort((a, b) => b.s - a.s || a.it.line - b.it.line)
    .map((x) => x.it);
});

watch([query, kindFilter], () => {
  selected.value = 0;
});

/** 从实时编辑缓冲解析代码结构（含未保存内容），保证零延迟 */
function parseLiveCodeSymbols(doc: string, path: string): StructItem[] {
  const ext = path.split(".").pop()?.toLowerCase() ?? "";
  const lines = doc.split(/\r?\n/);
  const out: StructItem[] = [];
  let curClass: string | null = null;
  let inVueScript = ext !== "vue";

  for (let i = 0; i < lines.length; i++) {
    const raw = lines[i];
    const t = raw.trim();
    if (ext === "vue") {
      const low = t.toLowerCase();
      const closeTag = "</" + "script";
      if (!inVueScript) {
        if (low.startsWith("<script") && !low.includes(closeTag + ">")) inVueScript = true;
        continue;
      }
      if (low.startsWith(closeTag)) {
        inVueScript = false;
        continue;
      }
    }
    if (!t || t.startsWith("//") || t.startsWith("*") || t.startsWith("/*") || t.startsWith("#")) {
      continue;
    }

    if (ext === "java" || ext === "kt" || ext === "kts") {
      const tm =
        /^(?:@[\w.]+(?:\([^)]*\))?\s+)*(?:(?:public|private|protected|static|final|abstract|sealed|data|open|inner)\s+)*(class|@?interface|enum|record|object)\s+([A-Za-z_$][\w$]*)/.exec(
          t,
        );
      if (tm) {
        const kind = tm[1] === "@interface" ? "interface" : tm[1] === "object" ? "class" : tm[1];
        curClass = tm[2];
        out.push({ name: tm[2], kind, line: i + 1, container: null, indent: 0 });
        continue;
      }
      if (/^(?:if|for|while|switch|catch|return|new|throw|else|try|package|import)\b/.test(t)) continue;
      const mm =
        /^(?:@[\w.]+(?:\([^)]*\))?\s+)*(?:(?:public|private|protected|static|final|synchronized|abstract|default|override|suspend)\s+)*(?:<[^>=]+>\s*)?(?:fun\s+)?[\w$.\[\]<>,? ]+?\s+([A-Za-z_$][\w$]*)\s*\([^)]*\)\s*(?:throws\s+[\w$., ]+)?[;{]/.exec(
          t,
        );
      if (mm) {
        out.push({ name: mm[1], kind: "method", line: i + 1, container: curClass, indent: curClass ? 1 : 0 });
        continue;
      }
      if (curClass && /^\s{1,8}(?:@[\w.]+(?:\([^)]*\))?\s+)*(?:public|private|protected|static|final)\s/.test(raw)) {
        const fm =
          /(?:public|private|protected|static|final|transient|volatile)\s+(?:(?:public|private|protected|static|final|transient|volatile)\s+)*(?:[A-Za-z_$][\w$.]*(?:\s*<[^;=()]+>)?(?:\[\])*)\s+([A-Za-z_$][\w$]*)\s*(?:=|;)/.exec(
            t,
          );
        if (fm) {
          out.push({ name: fm[1], kind: "field", line: i + 1, container: curClass, indent: 1 });
        }
      }
    } else if (["ts", "tsx", "js", "jsx", "mjs", "cjs", "vue"].includes(ext)) {
      const cls = /^(?:export\s+)?(?:default\s+)?(?:abstract\s+)?class\s+([A-Za-z_$][\w$]*)/.exec(t);
      if (cls) {
        curClass = cls[1];
        out.push({ name: cls[1], kind: "class", line: i + 1, container: null, indent: 0 });
        continue;
      }
      const itf = /^(?:export\s+)?(?:declare\s+)?(?:interface|type)\s+([A-Za-z_$][\w$]*)/.exec(t);
      if (itf) {
        out.push({ name: itf[1], kind: "interface", line: i + 1, container: null, indent: 0 });
        continue;
      }
      const fn = /^(?:export\s+)?(?:default\s+)?(?:async\s+)?function\s*\*?\s*([A-Za-z_$][\w$]*)/.exec(t);
      if (fn) {
        out.push({ name: fn[1], kind: "function", line: i + 1, container: null, indent: 0 });
        continue;
      }
      const arrow =
        /^(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=]+)?=\s*(?:async\s+)?(?:function\b|\([^)]*\)\s*(?::[^=]+)?=>|[A-Za-z_$][\w$]*\s*=>)/.exec(
          t,
        );
      if (arrow) {
        out.push({ name: arrow[1], kind: "function", line: i + 1, container: null, indent: 0 });
        continue;
      }
      const topVar = /^(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=]+)?=/.exec(raw);
      if (topVar) {
        out.push({ name: topVar[1], kind: "field", line: i + 1, container: null, indent: 0 });
      }
    } else if (ext === "py" || ext === "pyw") {
      const cls = /^class\s+([A-Za-z_]\w*)/.exec(t);
      if (cls) {
        curClass = cls[1];
        out.push({ name: cls[1], kind: "class", line: i + 1, container: null, indent: 0 });
        continue;
      }
      const def = /^(?:async\s+)?def\s+([A-Za-z_]\w*)/.exec(t);
      if (def) {
        const indented = /^\s+/.test(raw);
        out.push({
          name: def[1],
          kind: "function",
          line: i + 1,
          container: indented ? curClass : null,
          indent: indented ? 1 : 0,
        });
      }
    } else if (ext === "rs") {
      const st = /^(?:pub(?:\([^)]*\))?\s+)?(struct|enum|trait|type)\s+([A-Za-z_]\w*)/.exec(t);
      if (st) {
        out.push({ name: st[2], kind: st[1] === "struct" ? "class" : st[1] === "enum" ? "enum" : "interface", line: i + 1, container: null, indent: 0 });
        continue;
      }
      const fn = /^(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+([A-Za-z_]\w*)/.exec(t);
      if (fn) out.push({ name: fn[1], kind: "function", line: i + 1, container: null, indent: /^\s+/.test(raw) ? 1 : 0 });
    } else if (ext === "go") {
      const gt = /^type\s+([A-Za-z_]\w*)\s+(struct|interface)\b/.exec(t);
      if (gt) out.push({ name: gt[1], kind: gt[2] === "interface" ? "interface" : "class", line: i + 1, container: null, indent: 0 });
      const gf = /^func\s+(?:\([^)]*\)\s*)?([A-Za-z_]\w*)\s*\(/.exec(t);
      if (gf) out.push({ name: gf[1], kind: "function", line: i + 1, container: null, indent: 0 });
    }
  }
  return out;
}

async function loadStructure() {
  const path = editor.activePath;
  if (!path) {
    items.value = [];
    return;
  }
  if (isMarkdown(path)) {
    items.value = parseHeadings(editor.content).map((h) => ({
      name: h.text || "(空标题)",
      kind: `h${h.level}`,
      line: h.line + 1,
      container: null,
      indent: Math.max(0, h.level - 1),
    }));
    return;
  }
  editor.flushLiveEditor();
  const live = parseLiveCodeSymbols(editor.content, path);
  if (live.length) {
    items.value = live;
    return;
  }
  loading.value = true;
  try {
    const syms = await api.codeFileSymbols(path);
    items.value = syms.map((s) => ({
      name: s.name,
      kind: s.kind,
      line: s.line,
      container: s.container,
      indent: s.container ? 1 : 0,
    }));
  } catch {
    items.value = [];
  } finally {
    loading.value = false;
  }
}

watch(
  () => ui.structureOpen,
  async (open) => {
    if (!open) return;
    query.value = "";
    kindFilter.value = "all";
    await loadStructure();
    // 初始选中光标所在符号，仿 IDEA Ctrl+F12
    const idx = filtered.value.findIndex((it) => it.line === currentSymLine.value);
    selected.value = idx >= 0 ? idx : 0;
    void nextTick(() => {
      inputRef.value?.focus();
      document.getElementById(`fs-r-${selected.value}`)?.scrollIntoView({ block: "center" });
    });
  },
  { immediate: true },
);

function kindBadge(kind: string): string {
  if (kind.startsWith("h")) return kind.toUpperCase();
  return (
    {
      class: "C",
      interface: "I",
      enum: "E",
      record: "R",
      method: "M",
      function: "F",
      field: "A",
    }[kind] ?? "?"
  );
}

function move(delta: number) {
  const n = filtered.value.length;
  if (!n) return;
  selected.value = (selected.value + delta + n) % n;
  void nextTick(() =>
    document.getElementById(`fs-r-${selected.value}`)?.scrollIntoView({ block: "nearest" }),
  );
}

function chooseSelected() {
  const it = filtered.value[selected.value];
  if (it) jumpTo(it.line);
}

function jumpTo(line: number) {
  if (editor.activePath) {
    void import("../../lib/gotoDef").then((m) =>
      m.recordNavLocation(editor.activePath, editor.cursorLine),
    );
  }
  close();
  window.dispatchEvent(new CustomEvent("emd-goto-line", { detail: Math.max(0, line - 1) }));
}

function close() {
  ui.structureOpen = false;
}

function onKey(e: KeyboardEvent) {
  if (ui.structureOpen && e.key === "Escape") {
    e.preventDefault();
    close();
  }
}

onMounted(() => window.addEventListener("keydown", onKey));
onUnmounted(() => window.removeEventListener("keydown", onKey));
</script>

<style scoped>
.fs-modal {
  width: 560px;
  max-width: 92vw;
  margin-top: -12vh;
}
.fs-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 10px 14px 6px;
}
.fs-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-weight: 600;
  color: var(--text-normal);
  min-width: 0;
}
.fs-sub {
  font-size: var(--font-ui-smaller);
  font-weight: 400;
  color: var(--text-faint);
}
.fs-filters {
  display: inline-flex;
  gap: 3px;
}
.fs-pill {
  height: 22px;
  padding: 0 8px;
  border-radius: var(--radius-s);
  font-size: 11px;
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.fs-pill:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.fs-pill.is-on {
  background: var(--interactive-accent-hover-alt);
  color: var(--interactive-accent);
  font-weight: 600;
}
.fs-pill:active {
  transform: scale(0.96);
}
.fs-search-wrap {
  position: relative;
  display: flex;
  align-items: center;
  margin: 4px 12px 8px;
}
.fs-search-ico {
  position: absolute;
  left: 10px;
  color: var(--text-faint);
  pointer-events: none;
}
.fs-search {
  width: 100%;
  padding-left: 28px;
  padding-right: 34px;
}
.fs-cnt {
  position: absolute;
  right: 10px;
  font-size: 11px;
  color: var(--text-faint);
}
.fs-list {
  max-height: 52vh;
  min-height: 140px;
  overflow-y: auto;
  padding: 4px 8px 8px;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.fs-row {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 6px 10px;
  border-radius: var(--radius-s);
  color: var(--text-normal);
  text-align: left;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.fs-row.is-selected {
  background: var(--background-modifier-active-hover);
}
.fs-row.is-current .fs-name {
  color: var(--interactive-accent);
  font-weight: 600;
}
.fs-row:active {
  transform: scale(0.99);
}
.fs-kind {
  flex-shrink: 0;
  width: 18px;
  height: 18px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  font-size: 10px;
  font-weight: 700;
  font-family: var(--font-mono);
  background: var(--background-modifier-hover);
  color: var(--text-muted);
}
.fs-kind.k-class,
.fs-kind.k-interface,
.fs-kind.k-enum,
.fs-kind.k-record {
  background: var(--interactive-accent-hover-alt);
  color: var(--interactive-accent);
}
.fs-kind.k-method,
.fs-kind.k-function {
  background: var(--tag-background);
  color: var(--tag-color);
}
.fs-name {
  font-family: var(--font-mono);
  font-size: 13px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.fs-ct {
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.fs-ln {
  margin-left: auto;
  color: var(--text-faint);
  font-size: 11px;
  font-family: var(--font-mono);
  flex-shrink: 0;
}
.fs-empty {
  color: var(--text-faint);
  text-align: center;
  padding: 28px 10px;
  font-size: var(--font-ui-smaller);
}
.fs-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 6px 12px;
  border-top: 1px solid var(--background-modifier-border);
  color: var(--text-faint);
  font-size: 11px;
}
@media (hover: none) {
  .fs-pill:active,
  .fs-row:active {
    transform: none;
  }
}
</style>
