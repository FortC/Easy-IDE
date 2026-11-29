<template>
  <div class="tag-panel">
    <div v-if="!selectedTag" class="tp-wrap">
      <div class="emd-panel-header">
        <span>{{ t("tp.tags") }}</span>
        <span v-if="tags.length" class="tp-total">{{ visibleTags.length }}</span>
        <button
          class="tp-sort-btn"
          :title="sortBy === 'count' ? '当前按数量排序，点击切换按名称' : '当前按名称排序，点击切换按数量'"
          @click="toggleSort"
        >
          <Icon :name="sortBy === 'count' ? 'sliders' : 'list'" :size="12" />
          <span>{{ sortBy === "count" ? "热度" : "名称" }}</span>
        </button>
      </div>
      <div class="tp-filter">
        <Icon name="search" :size="12" class="tp-filter-ic" />
        <input
          v-model="query"
          type="text"
          class="tp-filter-input"
          placeholder="筛选标签…"
          @keydown.esc="query = ''"
        />
        <button v-if="query" class="tp-filter-x" @click="query = ''">
          <Icon name="x" :size="11" />
        </button>
      </div>
      <div class="tp-list">
        <div
          v-for="tg in visibleTags"
          :key="tg.tag"
          class="emd-tree-item tp-item"
          :style="itemIndent(tg.tag)"
          :title="`#${tg.tag}（${tg.count} 篇）`"
          @click="selectTag(tg.tag)"
        >
          <Icon name="tag" :size="12" class="tp-icon" />
          <span class="tp-name">{{ displayTag(tg.tag) }}</span>
          <span class="tp-n">{{ tg.count }}</span>
        </div>
        <div v-if="visibleTags.length === 0" class="tp-empty">
          {{ query ? "无匹配标签" : t("tp.empty") }}
        </div>
      </div>
    </div>
    <div v-else class="tp-results">
      <div class="emd-panel-header">
        <button class="tp-back" @click="selectedTag = ''">
          <Icon name="chevron-left" :size="13" />
        </button>
        <span class="tp-sel-title" :title="`#${selectedTag}`">#{{ selectedTag }}</span>
        <span class="tp-n">{{ matchNotes.length }}</span>
      </div>
      <div class="tp-notes">
        <div v-for="n in matchNotes" :key="n.path" class="emd-tree-item tp-note-item" @click="openNote(n.path)">
          <div class="tp-note-top">
            <Icon name="file-text" :size="13" class="tp-note-ic" />
            <span class="tp-note-title">{{ n.title }}</span>
          </div>
          <span class="tp-note-path">{{ n.path }}</span>
        </div>
        <div v-if="matchNotes.length === 0" class="tp-empty">{{ t("tag.noMatch") }}</div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import Icon from "../common/Icon.vue";
import { useNotesIndexStore } from "../../stores/notesIndex";
import { useEditorStore } from "../../stores/editor";
import { useUiStore } from "../../stores/ui";
import { api } from "../../ipc/tauri";
import { t } from "../../i18n";

const indexStore = useNotesIndexStore();
const editor = useEditorStore();
const ui = useUiStore();
const selectedTag = ref("");
const query = ref("");
const sortBy = ref<"name" | "count">("count");
const matchNotes = ref<{ path: string; title: string }[]>([]);

const tags = computed(() => indexStore.tags);

const visibleTags = computed(() => {
  const q = query.value.trim().toLowerCase();
  const base = q ? tags.value.filter((tg) => tg.tag.toLowerCase().includes(q)) : tags.value;
  if (sortBy.value === "count") {
    return [...base].sort((a, b) => b.count - a.count || a.tag.localeCompare(b.tag, "zh"));
  }
  return [...base].sort((a, b) => a.tag.localeCompare(b.tag, "zh"));
});

function toggleSort() {
  sortBy.value = sortBy.value === "count" ? "name" : "count";
}

function itemIndent(tag: string) {
  if (sortBy.value !== "name" || query.value.trim()) return undefined;
  const depth = tag.split("/").length - 1;
  return depth > 0 ? { paddingLeft: `${8 + Math.min(depth, 4) * 14}px` } : undefined;
}

function displayTag(tag: string): string {
  if (sortBy.value === "name" && !query.value.trim() && tag.includes("/")) {
    return tag.split("/").pop() || tag;
  }
  return `#${tag}`;
}

watch(selectedTag, async (tag) => {
  if (!tag) {
    matchNotes.value = [];
    return;
  }
  matchNotes.value = await api.searchByTag(tag);
});

function selectTag(tag: string) {
  selectedTag.value = tag;
}

function onSelectTagEvent(e: Event) {
  const tag = (e as CustomEvent<string>).detail;
  if (typeof tag === "string" && tag) selectedTag.value = tag;
}

onMounted(() => window.addEventListener("emd-select-tag", onSelectTagEvent));
onUnmounted(() => window.removeEventListener("emd-select-tag", onSelectTagEvent));

async function openNote(path: string) {
  await editor.openNote(path);
  ui.view = "editor";
}
</script>

<style scoped>
.tag-panel,
.tp-wrap {
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.tp-total {
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
}
.tp-sort-btn {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  padding: 2px 6px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.tp-sort-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.tp-sort-btn:active {
  transform: scale(0.96);
}
.tp-filter {
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 5px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.tp-filter-ic {
  color: var(--text-faint);
  flex-shrink: 0;
}
.tp-filter-input {
  flex: 1;
  min-width: 0;
  height: 22px;
  font-size: var(--font-ui-size);
  background: transparent;
  border: none;
  padding: 0;
}
.tp-filter-input:focus {
  border-color: transparent;
}
.tp-filter-x {
  color: var(--text-faint);
  padding: 2px;
  border-radius: var(--radius-s);
}
.tp-filter-x:hover {
  color: var(--text-normal);
  background: var(--background-modifier-hover);
}
.tp-list {
  flex: 1;
  overflow-y: auto;
  padding: 4px 6px;
}
.tp-item {
  gap: 7px;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.tp-item:active {
  transform: scale(0.98);
}
.tp-icon {
  color: var(--text-accent);
  flex-shrink: 0;
}
.tp-name {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tp-n {
  padding: 0 6px;
  border-radius: 8px;
  background: var(--background-modifier-hover);
  color: var(--text-faint);
  font-size: 10px;
  line-height: 16px;
  flex-shrink: 0;
}
.tp-empty {
  color: var(--text-faint);
  padding: 20px 10px;
  text-align: center;
  font-size: var(--font-ui-smaller);
  white-space: pre-line;
}
.tp-results {
  flex: 1;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.tp-sel-title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tp-back {
  padding: 3px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.tp-back:hover {
  color: var(--text-normal);
  background: var(--background-modifier-hover);
}
.tp-back:active {
  transform: scale(0.94);
}
.tp-notes {
  flex: 1;
  overflow-y: auto;
  padding: 4px 6px;
}
.tp-note-item {
  flex-direction: column;
  align-items: stretch;
  gap: 2px;
  height: auto;
  padding: 6px 8px;
  width: 100%;
}
.tp-note-top {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.tp-note-ic {
  color: var(--text-faint);
  flex-shrink: 0;
}
.tp-note-title {
  font-size: var(--font-ui-size);
  color: var(--text-normal);
  font-weight: 500;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tp-note-path {
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
  padding-left: 19px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
@media (hover: none) {
  .tp-sort-btn:active,
  .tp-item:active,
  .tp-back:active {
    transform: none;
  }
}
</style>
