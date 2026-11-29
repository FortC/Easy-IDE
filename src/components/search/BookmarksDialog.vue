<template>
  <transition name="emd-fade">
    <div v-if="ui.bookmarksOpen" class="emd-modal-bg" @click.self="close">
      <div class="emd-modal bm-modal" role="dialog" aria-modal="true" aria-label="书签列表">
        <div class="bm-head">
          <div class="bm-title">
            <Icon name="bookmark" :size="14" class="bm-title-ico" />
            <span>工作区书签</span>
            <span class="bm-cnt">{{ list.length }}</span>
          </div>
          <div class="bm-head-ops">
            <button
              v-if="editor.isOpen"
              class="emd-btn emd-btn-sm"
              title="为当前光标行添加或取消书签 (F11)"
              @click="toggleCur"
            >
              <Icon name="plus" :size="11" /> 切换当前行
            </button>
            <button
              v-if="list.length"
              class="emd-btn emd-btn-sm"
              title="清空全部书签"
              @click="confirmClear"
            >
              <Icon name="trash-2" :size="11" /> 清空
            </button>
            <button class="bm-x" aria-label="关闭" @click="close">
              <Icon name="x" :size="14" />
            </button>
          </div>
        </div>

        <div class="bm-search-wrap">
          <Icon name="search" :size="13" class="bm-search-ico" />
          <input
            ref="inputRef"
            v-model="query"
            type="text"
            class="bm-search"
            placeholder="筛选文件路径、代码片段或备注…"
            @keydown.down.prevent="move(1)"
            @keydown.up.prevent="move(-1)"
            @keydown.enter.prevent="chooseSelected"
            @keydown.esc.prevent="close"
          />
        </div>

        <div class="bm-list">
          <div
            v-for="(item, i) in filtered"
            :key="item.id"
            :id="`bm-r-${i}`"
            class="bm-row"
            :class="{ 'is-selected': i === selected }"
            @mousemove="selected = i"
            @click="jumpTo(item)"
          >
            <div class="bm-row-top">
              <Icon :name="iconForFile(item.path)" :size="13" class="bm-file-ico" />
              <span class="bm-file">{{ fileNameOf(item.path) }}</span>
              <span class="bm-ln">:{{ item.line }}</span>
              <span class="bm-dir">{{ dirOf(item.path) }}</span>
              <button
                class="bm-op"
                title="编辑备注"
                @click.stop="editNote(item)"
              >
                <Icon name="pencil" :size="11" />
              </button>
              <button
                class="bm-op is-del"
                title="移除此书签"
                @click.stop="removeOne(item.id)"
              >
                <Icon name="x" :size="11" />
              </button>
            </div>
            <div v-if="item.note" class="bm-note">{{ item.note }}</div>
            <div v-if="item.preview" class="bm-code">{{ item.preview }}</div>
          </div>

          <div v-if="filtered.length === 0" class="bm-empty">
            {{ query ? "没有匹配的书签" : "还没有书签，在编辑器任意行按 F11 即可快速标记" }}
          </div>
        </div>

        <div class="bm-foot">
          <span>F11 切换当前行书签 · Shift+F11 打开本列表</span>
          <span>Enter 跳转 · Esc 关闭</span>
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
import {
  clearAllBookmarks,
  loadBookmarks,
  removeBookmark,
  updateBookmarkNote,
  type BookmarkItem,
} from "../../lib/bookmarks";

const ui = useUiStore();
const editor = useEditorStore();
const inputRef = ref<HTMLInputElement>();
const query = ref("");
const list = ref<BookmarkItem[]>([]);
const selected = ref(0);

function reload() {
  list.value = loadBookmarks();
}

const filtered = computed(() => {
  const q = query.value.trim().toLowerCase();
  if (!q) return list.value;
  return list.value.filter(
    (b) =>
      b.path.toLowerCase().includes(q) ||
      b.preview.toLowerCase().includes(q) ||
      b.note.toLowerCase().includes(q),
  );
});

watch(query, () => {
  selected.value = 0;
});

watch(
  () => ui.bookmarksOpen,
  (open) => {
    if (!open) return;
    query.value = "";
    selected.value = 0;
    reload();
    void nextTick(() => inputRef.value?.focus());
  },
  { immediate: true },
);

function fileNameOf(path: string): string {
  return path.split("/").pop() || path;
}

function dirOf(path: string): string {
  const idx = path.lastIndexOf("/");
  return idx > 0 ? path.slice(0, idx) : "";
}

function move(delta: number) {
  const n = filtered.value.length;
  if (!n) return;
  selected.value = (selected.value + delta + n) % n;
  void nextTick(() =>
    document.getElementById(`bm-r-${selected.value}`)?.scrollIntoView({ block: "nearest" }),
  );
}

function chooseSelected() {
  const item = filtered.value[selected.value];
  if (item) void jumpTo(item);
}

async function jumpTo(item: BookmarkItem) {
  if (editor.activePath) {
    void import("../../lib/gotoDef").then((m) =>
      m.recordNavLocation(editor.activePath, editor.cursorLine),
    );
  }
  close();
  try {
    await editor.openNote(item.path, { line: Math.max(0, item.line - 1) });
    ui.view = "editor";
  } catch (e) {
    ui.notify(`无法打开书签文件：${String(e)}`, "error");
  }
}

async function toggleCur() {
  const { toggleCurrentLineBookmark } = await import("../../lib/editorContextMenu");
  await toggleCurrentLineBookmark();
  reload();
}

async function editNote(item: BookmarkItem) {
  const note = await ui.prompt(`编辑书签备注 · ${fileNameOf(item.path)}:${item.line}`, {
    message: "为该书签添加备注说明（如业务入口、排查记录）",
    initial: item.note,
    placeholder: "如：登录鉴权主入口 / 订单扣库存逻辑",
  });
  if (note === null) return;
  updateBookmarkNote(item.id, note);
  reload();
}

function removeOne(id: string) {
  removeBookmark(id);
  reload();
}

async function confirmClear() {
  const ok = await ui.confirm(`确定清空当前工作区的全部 ${list.value.length} 个书签？`, {
    title: "确认清空书签",
    danger: true,
    confirmText: "清空",
  });
  if (!ok) return;
  clearAllBookmarks();
  reload();
  ui.notify("已清空全部书签", "info");
}

function close() {
  ui.bookmarksOpen = false;
}

function onKey(e: KeyboardEvent) {
  if (ui.bookmarksOpen && e.key === "Escape") {
    e.preventDefault();
    close();
  }
}

onMounted(() => {
  window.addEventListener("keydown", onKey);
  window.addEventListener("emd-bookmarks-changed", reload);
});
onUnmounted(() => {
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("emd-bookmarks-changed", reload);
});
</script>

<style scoped>
.bm-modal {
  width: 620px;
  max-width: 92vw;
  margin-top: -10vh;
}
.bm-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 10px 14px 6px;
}
.bm-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-weight: 600;
  color: var(--text-normal);
}
.bm-title-ico {
  color: var(--interactive-accent);
}
.bm-cnt {
  font-size: 11px;
  color: var(--text-faint);
  font-weight: 400;
}
.bm-head-ops {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.bm-x {
  width: 24px;
  height: 24px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
}
.bm-x:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.bm-search-wrap {
  position: relative;
  display: flex;
  align-items: center;
  margin: 4px 12px 8px;
}
.bm-search-ico {
  position: absolute;
  left: 10px;
  color: var(--text-faint);
  pointer-events: none;
}
.bm-search {
  width: 100%;
  padding-left: 28px;
}
.bm-list {
  max-height: 52vh;
  min-height: 150px;
  overflow-y: auto;
  padding: 4px 8px 8px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.bm-row {
  padding: 7px 10px;
  border-radius: var(--radius-s);
  cursor: pointer;
  display: flex;
  flex-direction: column;
  gap: 3px;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.bm-row.is-selected {
  background: var(--background-modifier-active-hover);
}
.bm-row:active {
  transform: scale(0.99);
}
.bm-row-top {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.bm-file-ico {
  color: var(--text-muted);
  flex-shrink: 0;
}
.bm-file {
  font-weight: 500;
  color: var(--text-normal);
  white-space: nowrap;
}
.bm-ln {
  color: var(--interactive-accent);
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
}
.bm-dir {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
}
.bm-op {
  opacity: 0;
  width: 20px;
  height: 20px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-faint);
  flex-shrink: 0;
}
.bm-row:hover .bm-op,
.bm-row.is-selected .bm-op {
  opacity: 0.8;
}
.bm-op:hover {
  opacity: 1 !important;
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.bm-op.is-del:hover {
  color: var(--text-error);
}
.bm-note {
  padding-left: 19px;
  color: var(--text-accent);
  font-size: var(--font-ui-smaller);
}
.bm-code {
  padding-left: 19px;
  color: var(--text-muted);
  font-family: var(--font-mono);
  font-size: 11px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.bm-empty {
  color: var(--text-faint);
  text-align: center;
  padding: 32px 12px;
  font-size: var(--font-ui-smaller);
}
.bm-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 6px 12px;
  border-top: 1px solid var(--background-modifier-border);
  color: var(--text-faint);
  font-size: 11px;
}
@media (hover: none) {
  .bm-row:active {
    transform: none;
  }
}
</style>
