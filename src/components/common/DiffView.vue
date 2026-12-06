<template>
  <div class="dv-wrap">
    <div v-if="rows.length > 0" class="dv-head">
      <div class="dv-stats">
        <span v-if="stats.add > 0" class="dv-stat is-add">+{{ stats.add }}</span>
        <span v-if="stats.del > 0" class="dv-stat is-del">-{{ stats.del }}</span>
        <span v-if="stats.add === 0 && stats.del === 0" class="dv-stat">{{ rows.length }} 行</span>
      </div>
      <button type="button" class="dv-copy" :title="t('c.copy')" @click="copyDiff">
        <Icon :name="copied ? 'check' : 'copy'" :size="11" />
        <span>{{ copied ? "已复制" : t("c.copy") }}</span>
      </button>
    </div>
    <div class="dv-body">
      <div
        v-for="(r, i) in rows"
        :key="i"
        class="dv-line"
        :class="[`is-${r.kind}`, { 'is-comment': r.isComment }]"
      >
        <span class="dv-ln">{{ r.oldNo }}</span>
        <span class="dv-ln">{{ r.newNo }}</span>
        <span class="dv-mark">{{ r.mark }}</span>
        <span class="dv-text">{{ r.text }}</span>
      </div>
      <div v-if="rows.length === 0" class="dv-empty">{{ t("gt.noDiff") }}</div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from "vue";
import Icon from "./Icon.vue";
import { isCommentLine } from "../../lib/commentLine";
import { t } from "../../i18n";

const props = defineProps<{ diff: string; path?: string }>();
const copied = ref(false);

interface ParsedRow {
  kind: "add" | "del" | "hunk" | "meta" | "ctx";
  oldNo: string;
  newNo: string;
  mark: string;
  text: string;
  isComment: boolean;
}

const rows = computed<ParsedRow[]>(() => {
  if (!props.diff) return [];
  const rawLines = props.diff.split(/\r?\n/);
  const out: ParsedRow[] = [];
  let oldLine = 0;
  let newLine = 0;
  let curPath = props.path || "";

  for (const raw of rawLines) {
    if (!raw && out.length === 0) continue;
    if (raw.startsWith("+++ ")) {
      const p = raw.slice(4).trim().replace(/^b\//, "");
      if (p && p !== "/dev/null") curPath = p;
      out.push({ kind: "meta", oldNo: "", newNo: "", mark: "", text: raw, isComment: false });
      continue;
    }
    if (
      raw.startsWith("--- ") ||
      raw.startsWith("diff ") ||
      raw.startsWith("index ") ||
      raw.startsWith("Index: ") ||
      raw.startsWith("===")
    ) {
      out.push({ kind: "meta", oldNo: "", newNo: "", mark: "", text: raw, isComment: false });
      continue;
    }
    if (raw.startsWith("@@")) {
      const m = /@@\s*-(\d+)(?:,\d+)?\s+\+(\d+)(?:,\d+)?\s*@@/.exec(raw);
      if (m) {
        oldLine = Number(m[1]) - 1;
        newLine = Number(m[2]) - 1;
      }
      out.push({ kind: "hunk", oldNo: "…", newNo: "…", mark: "@", text: raw, isComment: false });
      continue;
    }
    if (raw.startsWith("+")) {
      newLine++;
      const body = raw.slice(1);
      out.push({
        kind: "add",
        oldNo: "",
        newNo: String(newLine),
        mark: "+",
        text: body,
        isComment: isCommentLine(body, curPath),
      });
      continue;
    }
    if (raw.startsWith("-")) {
      oldLine++;
      const body = raw.slice(1);
      out.push({
        kind: "del",
        oldNo: String(oldLine),
        newNo: "",
        mark: "-",
        text: body,
        isComment: isCommentLine(body, curPath),
      });
      continue;
    }
    const body = raw.startsWith(" ") ? raw.slice(1) : raw;
    if (!body && out.length === 0) continue;
    oldLine++;
    newLine++;
    out.push({
      kind: "ctx",
      oldNo: oldLine > 0 ? String(oldLine) : "",
      newNo: newLine > 0 ? String(newLine) : "",
      mark: " ",
      text: body,
      isComment: isCommentLine(body, curPath),
    });
  }
  return out;
});

const stats = computed(() => {
  let add = 0;
  let del = 0;
  for (const r of rows.value) {
    if (r.kind === "add") add++;
    else if (r.kind === "del") del++;
  }
  return { add, del };
});

function copyDiff() {
  if (!props.diff) return;
  void navigator.clipboard.writeText(props.diff).then(() => {
    copied.value = true;
    setTimeout(() => (copied.value = false), 1400);
  });
}
</script>

<style scoped>
.dv-wrap {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  background: var(--background-primary);
}
.dv-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 3px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
  flex-shrink: 0;
}
.dv-stats {
  display: flex;
  align-items: center;
  gap: 8px;
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 600;
}
.dv-stat {
  color: var(--text-faint);
}
.dv-stat.is-add {
  color: var(--text-success);
}
.dv-stat.is-del {
  color: var(--text-error);
}
.dv-copy {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 1px 6px;
  border-radius: var(--radius-s);
  font-size: 11px;
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.dv-copy:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.dv-copy:active {
  transform: scale(0.95);
}
@media (hover: none) {
  .dv-copy:active {
    transform: none;
  }
}
.dv-body {
  flex: 1;
  min-height: 0;
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  line-height: 1.5;
  overflow: auto;
  padding: 2px 0;
  user-select: text;
  -webkit-user-select: text;
}
.dv-line {
  display: flex;
  align-items: stretch;
  min-width: 100%;
  width: max-content;
  padding-right: 10px;
}
.dv-ln {
  flex-shrink: 0;
  width: 34px;
  padding: 0 5px;
  text-align: right;
  font-size: 10.5px;
  color: var(--text-faint);
  user-select: none;
  border-right: 1px solid var(--background-modifier-border);
}
.dv-mark {
  flex-shrink: 0;
  width: 16px;
  text-align: center;
  color: var(--text-faint);
  user-select: none;
}
.dv-text {
  white-space: pre;
  color: var(--text-normal);
}
.dv-line.is-ctx .dv-text {
  color: var(--text-muted);
}
.dv-line.is-ctx.is-comment {
  background: var(--diff-cmt-bg);
}
.dv-line.is-comment .dv-text {
  font-style: italic;
  opacity: 0.78;
}
.dv-line.is-add {
  background: var(--diff-add-bg);
}
.dv-line.is-add .dv-ln {
  background: var(--diff-add-gutter);
}
.dv-line.is-add .dv-mark,
.dv-line.is-add .dv-text {
  color: var(--text-success);
}
.dv-line.is-del {
  background: var(--diff-del-bg);
}
.dv-line.is-del .dv-ln {
  background: var(--diff-del-gutter);
}
.dv-line.is-del .dv-mark,
.dv-line.is-del .dv-text {
  color: var(--text-error);
}
.dv-line.is-hunk {
  background: var(--diff-hunk-bg);
  margin: 2px 0;
}
.dv-line.is-hunk .dv-mark,
.dv-line.is-hunk .dv-text {
  color: var(--interactive-accent);
  font-size: 11px;
}
.dv-line.is-meta {
  background: var(--background-secondary);
}
.dv-line.is-meta .dv-text {
  color: var(--text-faint);
  font-size: 11px;
}
.dv-empty {
  color: var(--text-faint);
  text-align: center;
  padding: 16px;
}
</style>
