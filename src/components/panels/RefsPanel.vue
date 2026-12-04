<template>
  <div class="refs-panel">
    <div class="emd-panel-header">
      <span>{{ t("rf.title") }}</span>
      <span v-if="totalCount > 0" class="rf-n">{{ totalCount }}</span>
    </div>

    <!-- 手动检索栏（支持直接输入任意符号名，或通过 Alt+F7 自动填入） -->
    <div class="rf-bar">
      <div class="rf-in-wrap">
        <Icon name="search" :size="12" class="rf-in-ico" />
        <input
          v-model="draft"
          type="text"
          class="rf-in"
          placeholder="输入类/方法/字段名查全项目引用…"
          @keydown.enter.prevent="commitSearch"
        />
      </div>
      <label class="rf-opt" title="过滤纯注释行">
        <input v-model="skipComments" type="checkbox" />
        <span>去注释</span>
      </label>
    </div>

    <!-- 当前文件快捷锚点（类 / 接口 / 方法） -->
    <div v-if="isCodeFile && anchors.length > 0" class="rf-anchors">
      <button
        v-for="a in anchors"
        :key="a"
        class="rf-anchor"
        :class="{ 'is-on': anchor === a }"
        :title="t('rf.anchorTitle')"
        @click="runFor(a)"
      >
        {{ a }}
      </button>
    </div>

    <!-- 未选符号时引导 -->
    <div v-if="!anchor" class="rf-empty">
      {{ isCodeFile ? "输入符号名，或在代码中按 Alt+F7 查找全部引用" : t("rf.noFile") }}
    </div>
    <div v-else-if="searching" class="rf-empty">
      <span class="rf-dots"><i /><i /><i /></span> 正在全项目查找「{{ anchor }}」…
    </div>
    <div v-else-if="totalCount === 0" class="rf-empty">
      未找到「{{ anchor }}」的引用位置
    </div>

    <!-- 仿 IDEA Find Usages 分组树：按文件折叠 + 定义/导入/调用徽标 + 命中高亮 -->
    <div v-else class="rf-scroll">
      <div v-for="grp in grouped" :key="grp.path" class="rf-grp">
        <button class="rf-grp-hd" :title="grp.path" @click="toggleGroup(grp.path)">
          <Icon :name="collapsed.has(grp.path) ? 'chevron-right' : 'chevron-down'" :size="11" />
          <Icon :name="iconForFile(grp.path)" :size="12" class="rf-f-ico" />
          <span class="rf-f-name">{{ grp.name }}</span>
          <span class="rf-f-dir">{{ grp.dir }}</span>
          <span class="rf-f-cnt">{{ grp.hits.length }}</span>
        </button>

        <div v-if="!collapsed.has(grp.path)" class="rf-grp-body">
          <button
            v-for="h in grp.hits"
            :key="h.path + ':' + h.line"
            class="rf-hit"
            :title="`${h.path}:${h.line}`"
            @click="jump(h.path, h.line)"
          >
            <span class="rf-badge" :class="'b-' + h.role">{{ roleLabel(h.role) }}</span>
            <span class="rf-ln">{{ h.line }}</span>
            <span class="rf-code" :class="{ 'is-comment': isCommentLine(h.text, h.path) }" v-html="highlight(h.text)" />
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import Icon from "../common/Icon.vue";
import { useEditorStore } from "../../stores/editor";
import { api } from "../../ipc/tauri";
import { iconForFile, isMarkdown } from "../../lib/filetypes";
import { isCommentLine } from "../../lib/commentLine";
import type { CodeSymbol, SymbolHit, TextHit } from "../../types";
import { t } from "../../i18n";

type UsageRole = "def" | "import" | "use";

interface UsageHit {
  path: string;
  line: number;
  text: string;
  role: UsageRole;
}

const OUTER_KINDS = ["class", "interface", "enum", "record"];

const editor = useEditorStore();
const isCodeFile = computed(() => !!editor.activePath && !isMarkdown(editor.activePath));
const fileSymbols = ref<CodeSymbol[]>([]);
const anchor = ref("");
const draft = ref("");
const skipComments = ref(true);
const rawHits = ref<UsageHit[]>([]);
const searching = ref(false);
const collapsed = ref<Set<string>>(new Set());
let seq = 0;

const anchors = computed(() => {
  const outer = fileSymbols.value.filter((s) => OUTER_KINDS.includes(s.kind) && s.name);
  if (outer.length > 0) return Array.from(new Set(outer.map((s) => s.name))).slice(0, 6);
  const any = fileSymbols.value.filter((s) => s.name && !s.container);
  return Array.from(new Set(any.map((s) => s.name))).slice(0, 6);
});

watch(
  () => [editor.activePath, editor.savedContent] as const,
  async () => {
    const path = editor.activePath;
    if (!path || isMarkdown(path)) {
      fileSymbols.value = [];
      return;
    }
    try {
      fileSymbols.value = await api.codeFileSymbols(path);
    } catch {
      fileSymbols.value = [];
    }
    if (!anchor.value && anchors.value.length > 0) {
      runFor(anchors.value[0]);
    }
  },
  { immediate: true },
);

function runFor(word: string) {
  const w = word.trim();
  if (!w) return;
  draft.value = w;
  anchor.value = w;
}

function commitSearch() {
  runFor(draft.value);
}

function isWholeWordHit(line: string, word: string): boolean {
  const esc = word.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  // 按标识符边界精确过滤（避免查 User 误命 UserService / getUser）
  const re = new RegExp(`(?:^|[^\\p{L}\\p{N}_$])${esc}(?:$|[^\\p{L}\\p{N}_$])`, "u");
  return re.test(line);
}

function classifyRole(line: string, isDefLine: boolean): UsageRole {
  if (isDefLine) return "def";
  const t = line.trim();
  if (/^(?:import|from|package|use)\b/.test(t)) return "import";
  return "use";
}

watch(anchor, async (word) => {
  if (!word) {
    rawHits.value = [];
    return;
  }
  const token = ++seq;
  searching.value = true;
  collapsed.value = new Set();
  try {
    const [textRes, symRes] = await Promise.all([
      api.codeTextSearch(word, true, 500).catch((): TextHit[] => []),
      api.codeSymbolSearch(word, null, 60).catch((): SymbolHit[] => []),
    ]);
    if (token !== seq) return;

    const defSet = new Set<string>();
    for (const s of symRes) {
      if (s.name === word) defSet.add(`${s.path}:${s.line}`);
    }

    const out: UsageHit[] = [];
    const seen = new Set<string>();
    for (const h of textRes) {
      if (!isWholeWordHit(h.text, word)) continue;
      const key = `${h.path}:${h.line_no}`;
      if (seen.has(key)) continue;
      seen.add(key);
      out.push({
        path: h.path,
        line: h.line_no,
        text: h.text.trim(),
        role: classifyRole(h.text, defSet.has(key)),
      });
    }
    rawHits.value = out;
  } finally {
    if (token === seq) searching.value = false;
  }
});

const visibleHits = computed(() =>
  skipComments.value ? rawHits.value.filter((h) => h.role === "def" || !isCommentLine(h.text, h.path)) : rawHits.value,
);

const totalCount = computed(() => visibleHits.value.length);

const grouped = computed(() => {
  const map = new Map<string, UsageHit[]>();
  for (const h of visibleHits.value) {
    const arr = map.get(h.path) ?? [];
    arr.push(h);
    map.set(h.path, arr);
  }
  const curPath = editor.activePath;
  return Array.from(map.entries())
    .map(([path, hits]) => {
      const idx = path.lastIndexOf("/");
      const hasDef = hits.some((h) => h.role === "def");
      return {
        path,
        name: idx >= 0 ? path.slice(idx + 1) : path,
        dir: idx > 0 ? path.slice(0, idx) : "",
        hits: hits.sort((a, b) => a.line - b.line),
        rank: (hasDef ? 0 : 1) + (path === curPath ? -0.5 : 0),
      };
    })
    .sort((a, b) => a.rank - b.rank || b.hits.length - a.hits.length || a.path.localeCompare(b.path));
});

function toggleGroup(path: string) {
  const next = new Set(collapsed.value);
  if (next.has(path)) next.delete(path);
  else next.add(path);
  collapsed.value = next;
}

function roleLabel(role: UsageRole): string {
  return role === "def" ? "定义" : role === "import" ? "导入" : "引用";
}

function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

function highlight(line: string): string {
  const w = anchor.value;
  if (!w) return escapeHtml(line);
  const esc = w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const re = new RegExp(`(?<![\\p{L}\\p{N}_$])${esc}(?![\\p{L}\\p{N}_$])`, "gu");
  let out = "";
  let last = 0;
  let m: RegExpExecArray | null;
  while ((m = re.exec(line)) !== null) {
    out += escapeHtml(line.slice(last, m.index));
    out += `<mark class="rf-hl">${escapeHtml(m[0])}</mark>`;
    last = m.index + m[0].length;
  }
  out += escapeHtml(line.slice(last));
  return out;
}

async function jump(path: string, line: number) {
  if (editor.activePath) {
    void import("../../lib/gotoDef").then((m) =>
      m.recordNavLocation(editor.activePath, editor.cursorLine),
    );
  }
  if (editor.isDirty) await editor.save();
  await editor.openNote(path, { line: Math.max(0, line - 1) });
}

function onFindUsages(ev: Event) {
  const word = (ev as CustomEvent<string>).detail;
  if (typeof word === "string" && word.trim()) {
    runFor(word);
  }
}

onMounted(() => window.addEventListener("emd-find-usages", onFindUsages));
onUnmounted(() => window.removeEventListener("emd-find-usages", onFindUsages));
</script>

<style scoped>
.refs-panel {
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.rf-n {
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
  font-weight: 400;
}
.rf-bar {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 6px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.rf-in-wrap {
  position: relative;
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
}
.rf-in-ico {
  position: absolute;
  left: 7px;
  color: var(--text-faint);
  pointer-events: none;
}
.rf-in {
  width: 100%;
  height: 25px;
  padding: 0 8px 0 24px;
  font-size: var(--font-ui-smaller);
}
.rf-opt {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
  cursor: pointer;
  user-select: none;
}
.rf-anchors {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  padding: 6px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.rf-anchor {
  padding: 2px 7px;
  border-radius: var(--radius-s);
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.rf-anchor:hover {
  color: var(--text-normal);
  background: var(--background-modifier-hover);
}
.rf-anchor.is-on {
  color: var(--interactive-accent);
  border-color: var(--interactive-accent);
  background: var(--interactive-accent-hover-alt);
}
.rf-anchor:active {
  transform: scale(0.96);
}
.rf-scroll {
  flex: 1;
  overflow-y: auto;
  padding: 4px 6px 8px;
}
.rf-grp {
  margin-bottom: 4px;
}
.rf-grp-hd {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 4px 6px;
  border-radius: var(--radius-s);
  color: var(--text-normal);
  font-size: var(--font-ui-smaller);
  text-align: left;
}
.rf-grp-hd:hover {
  background: var(--background-modifier-hover);
}
.rf-f-ico {
  color: var(--text-muted);
  flex-shrink: 0;
}
.rf-f-name {
  font-weight: 500;
  white-space: nowrap;
}
.rf-f-dir {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text-faint);
  font-size: 11px;
}
.rf-f-cnt {
  flex-shrink: 0;
  padding: 0 5px;
  border-radius: var(--radius-s);
  background: var(--background-modifier-hover);
  color: var(--text-muted);
  font-size: 10px;
}
.rf-grp-body {
  padding-left: 12px;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.rf-hit {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 4px 6px;
  border-radius: var(--radius-s);
  text-align: left;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.rf-hit:hover {
  background: var(--background-modifier-hover);
}
.rf-hit:active {
  transform: scale(0.99);
}
.rf-badge {
  flex-shrink: 0;
  padding: 0 4px;
  border-radius: 3px;
  font-size: 10px;
  background: var(--background-modifier-hover);
  color: var(--text-muted);
}
.rf-badge.b-def {
  background: var(--interactive-accent-hover-alt);
  color: var(--interactive-accent);
  font-weight: 600;
}
.rf-badge.b-import {
  color: var(--text-faint);
}
.rf-ln {
  flex-shrink: 0;
  min-width: 28px;
  text-align: right;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-faint);
}
.rf-code {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-muted);
}
.rf-code.is-comment {
  background: var(--background-modifier-hover);
  border-radius: 3px;
  padding: 0 4px;
  color: var(--text-faint);
  font-style: italic;
}
:deep(.rf-hl) {
  background: var(--interactive-accent-hover-alt);
  color: var(--text-normal);
  border-radius: 2px;
  padding: 0 1px;
}
.rf-empty {
  color: var(--text-faint);
  text-align: center;
  padding: 24px 12px;
  font-size: var(--font-ui-smaller);
}
.rf-dots {
  display: inline-flex;
  gap: 3px;
  margin-right: 4px;
  vertical-align: middle;
}
.rf-dots i {
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background: var(--text-faint);
  animation: rf-p 1s infinite ease-in-out;
}
.rf-dots i:nth-child(2) {
  animation-delay: 0.15s;
}
.rf-dots i:nth-child(3) {
  animation-delay: 0.3s;
}
@keyframes rf-p {
  0%, 80%, 100% { opacity: 0.25; }
  40% { opacity: 1; }
}
@media (hover: none) {
  .rf-anchor:active,
  .rf-hit:active {
    transform: none;
  }
}
</style>
