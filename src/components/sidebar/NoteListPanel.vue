<template>
  <div class="nl-panel">
    <div class="emd-panel-header">
      <Icon name="file-text" :size="13" />
      <span>{{ t("ab.notes") }}</span>
      <span class="nl-count">{{ filtered.length }}</span>
      <button
        v-if="grouped.length > 1"
        class="nl-tool-btn"
        :title="allCollapsed ? '全部展开分组' : '全部折叠分组'"
        @click="toggleCollapseAll"
      >
        <Icon :name="allCollapsed ? 'maximize-2' : 'minimize-2'" :size="12" />
      </button>
      <button class="nl-tool-btn" :title="t('fe.newNote')" @click="ui.openNewNote()">
        <Icon name="plus" :size="13" />
      </button>
    </div>
    <div class="nl-filter">
      <input
        v-model="filterRaw"
        type="text"
        class="nl-filter-input"
        :placeholder="t('nl.filterPh')"
        @keydown.esc="filterRaw = ''"
      />
      <button v-if="filterRaw" class="nl-filter-x" title="清空筛选" @click="filterRaw = ''">
        <Icon name="x" :size="11" />
      </button>
    </div>

    <!-- 虚拟滚动列表：万级 .md 仅渲染可视区 ~35 行，打开与滚动恒定 60fps -->
    <div ref="listEl" class="nl-list" @scroll.passive="onScroll">
      <div v-if="flatRows.length > 0" class="nl-spacer" :style="{ height: totalHeight + 'px' }">
        <div class="nl-window" :style="{ transform: `translateY(${offsetY}px)` }">
          <template v-for="row in visibleRows" :key="row.key">
            <div
              v-if="row.kind === 'group'"
              class="nl-group-row"
              :title="row.label"
              @click="toggleFolder(row.folder)"
            >
              <Icon :name="collapsed.has(row.folder) ? 'chevron-right' : 'chevron-down'" :size="11" />
              <span class="nl-group-name">{{ row.label }}</span>
              <span class="nl-group-cnt">{{ row.count }}</span>
            </div>
            <div
              v-else
              class="emd-tree-item nl-item"
              :class="{ 'is-active': editor.activePath === row.note.path }"
              :title="row.note.path"
              draggable="true"
              @dragstart="onDragStart($event, row.note)"
              @click="openNote(row.note)"
              @contextmenu.prevent="showMenu($event, row.note)"
            >
              <Icon name="file-text" :size="13" class="nl-icon" />
              <span class="nl-title">{{ row.note.title }}</span>
              <button
                class="nl-ai-btn"
                title="加入右侧 AI 对话上下文"
                @click.stop="addNoteToAi(row.note)"
              >
                <Icon name="zap" :size="11" />
              </button>
              <span class="nl-date">{{ fmtDate(row.note.mtime) }}</span>
            </div>
          </template>
        </div>
      </div>
      <div v-else class="nl-empty">{{ t("nl.empty") }}</div>
    </div>

    <DropdownMenu
      :open="menu.visible"
      :x="menu.x"
      :y="menu.y"
      :items="menuItems"
      @select="onMenuSelect"
      @close="menu.visible = false"
    />
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref, watch } from "vue";
import Icon from "../common/Icon.vue";
import DropdownMenu, { type DropItem } from "../common/DropdownMenu.vue";
import { useEditorStore } from "../../stores/editor";
import { useNotesIndexStore } from "../../stores/notesIndex";
import { useSettingsStore } from "../../stores/settings";
import { useUiStore } from "../../stores/ui";
import { useVaultStore } from "../../stores/vault";
import { useAgentStore } from "../../stores/agent";
import { api } from "../../ipc/tauri";
import { t, tf } from "../../i18n";
import type { NoteIndex } from "../../types";

const ROW_H = 26;
const OVERSCAN = 10;

const editor = useEditorStore();
const indexStore = useNotesIndexStore();
const settings = useSettingsStore();
const ui = useUiStore();
const vault = useVaultStore();
const agent = useAgentStore();

const listEl = ref<HTMLElement>();
const filterRaw = ref("");
const filter = ref("");
let filterTimer: ReturnType<typeof setTimeout> | null = null;

watch(filterRaw, (v) => {
  if (filterTimer) clearTimeout(filterTimer);
  // 小项目即时响应；md 超过 150 篇时防抖 100ms 避免逐键重算
  if (indexStore.notes.length <= 150 || !v.trim()) {
    filter.value = v;
    return;
  }
  filterTimer = setTimeout(() => {
    filter.value = v;
  }, 100);
});

/** 折叠的目录集合（空 = 全部展开） */
const collapsed = ref(new Set<string>());

/** 笔记清单：全部 .md，剔除小计/日记目录（它们各自独立维护，V3） */
const filtered = computed<NoteIndex[]>(() => {
  const jotDir = (settings.data.jot_dir || "jots").replace(/^\/+|\/+$/g, "");
  const dailyDir = (settings.data.daily_dir || "daily").replace(/^\/+|\/+$/g, "");
  const q = filter.value.trim().toLowerCase();
  const out: NoteIndex[] = [];
  for (const n of indexStore.notes) {
    const slash = n.path.indexOf("/");
    const top = slash > 0 ? n.path.slice(0, slash) : n.path;
    if (top === jotDir || top === dailyDir || top === "jots" || top === "daily") continue;
    if (q && !n.title.toLowerCase().includes(q) && !n.path.toLowerCase().includes(q)) continue;
    out.push(n);
  }
  out.sort((a, b) => b.mtime - a.mtime);
  return out;
});

/** 按目录分组（根目录在最前），组内已按修改时间倒序 */
const grouped = computed(() => {
  const map = new Map<string, NoteIndex[]>();
  for (const n of filtered.value) {
    const slash = n.path.lastIndexOf("/");
    const folder = slash > 0 ? n.path.slice(0, slash) : "";
    let arr = map.get(folder);
    if (!arr) {
      arr = [];
      map.set(folder, arr);
    }
    arr.push(n);
  }
  return [...map.entries()]
    .sort((a, b) => (a[0] === "" ? -1 : b[0] === "" ? 1 : a[0].localeCompare(b[0])))
    .map(([folder, items]) => ({ folder, items }));
});

const allCollapsed = computed(
  () => grouped.value.length > 0 && grouped.value.every((g) => collapsed.value.has(g.folder)),
);

function toggleFolder(folder: string) {
  const s = new Set(collapsed.value);
  if (s.has(folder)) s.delete(folder);
  else s.add(folder);
  collapsed.value = s;
}

function toggleCollapseAll() {
  if (allCollapsed.value) {
    collapsed.value = new Set();
  } else {
    collapsed.value = new Set(grouped.value.map((g) => g.folder));
  }
  if (listEl.value) listEl.value.scrollTop = 0;
  scrollTop.value = 0;
}

type FlatRow =
  | { kind: "group"; key: string; folder: string; label: string; count: number }
  | { kind: "note"; key: string; note: NoteIndex };

/** 扁平化供虚拟滚动切片 */
const flatRows = computed<FlatRow[]>(() => {
  const rows: FlatRow[] = [];
  const rootLbl = t("nl.root");
  const isFiltering = !!filter.value.trim();
  for (const g of grouped.value) {
    rows.push({
      kind: "group",
      key: `g:${g.folder}`,
      folder: g.folder,
      label: g.folder || rootLbl,
      count: g.items.length,
    });
    if (!isFiltering && collapsed.value.has(g.folder)) continue;
    for (const note of g.items) {
      rows.push({ kind: "note", key: note.path, note });
    }
  }
  return rows;
});

// ---- 零依赖定高虚拟滚动 ----
const scrollTop = ref(0);
const viewportH = ref(600);
let scrollRaf = 0;
let resizeObs: ResizeObserver | null = null;
let resizeRaf = 0;

function onScroll() {
  if (scrollRaf) return;
  scrollRaf = requestAnimationFrame(() => {
    scrollRaf = 0;
    if (listEl.value) scrollTop.value = listEl.value.scrollTop;
  });
}

const totalHeight = computed(() => flatRows.value.length * ROW_H);
const startIdx = computed(() => Math.max(0, Math.floor(scrollTop.value / ROW_H) - OVERSCAN));
const endIdx = computed(() =>
  Math.min(flatRows.value.length, Math.ceil((scrollTop.value + viewportH.value) / ROW_H) + OVERSCAN),
);
const offsetY = computed(() => startIdx.value * ROW_H);
const visibleRows = computed(() => flatRows.value.slice(startIdx.value, endIdx.value));

watch(filter, () => {
  scrollTop.value = 0;
  if (listEl.value) listEl.value.scrollTop = 0;
});

onMounted(() => {
  const el = listEl.value;
  if (!el) return;
  viewportH.value = el.clientHeight || 600;
  resizeObs = new ResizeObserver((entries) => {
    const h = entries[0]?.contentRect.height;
    if (!h) return;
    if (resizeRaf) cancelAnimationFrame(resizeRaf);
    resizeRaf = requestAnimationFrame(() => {
      resizeRaf = 0;
      viewportH.value = Math.ceil(h);
    });
  });
  resizeObs.observe(el);
});

onUnmounted(() => {
  if (filterTimer) clearTimeout(filterTimer);
  if (scrollRaf) cancelAnimationFrame(scrollRaf);
  if (resizeRaf) cancelAnimationFrame(resizeRaf);
  resizeObs?.disconnect();
});

function fmtDate(mtime: number): string {
  const d = new Date(mtime * 1000);
  const pad = (x: number) => String(x).padStart(2, "0");
  return `${d.getMonth() + 1}-${pad(d.getDate())}`;
}

async function openNote(n: NoteIndex) {
  if (editor.isDirty) editor.save();
  await editor.openNote(n.path);
  ui.view = "editor";
}

// ---- 右键菜单：加入 AI 对话 / 打开 / 删除 ----
const menu = reactive({ visible: false, x: 0, y: 0, target: null as NoteIndex | null });

const menuItems = computed<DropItem[]>(() => [
  { key: "ai-add", label: "加入 AI 对话上下文", icon: "zap", hint: "@笔记" },
  { key: "open", label: t("dc.open"), icon: "file-text" },
  { key: "sep", label: "", separator: true },
  { key: "delete", label: t("fe.delete"), icon: "trash-2", danger: true },
]);

function addNoteToAi(n: NoteIndex) {
  agent.attachFiles([
    {
      name: n.title || n.path.split("/").pop() || n.path,
      path: n.path,
      kind: "note",
    },
  ]);
  ui.notify(`已将笔记「${n.title}」加入 AI 对话`, "success");
}

function onDragStart(ev: DragEvent, n: NoteIndex) {
  ev.dataTransfer?.setData(
    "application/x-easyide-path",
    JSON.stringify({
      name: n.title || n.path.split("/").pop() || n.path,
      path: n.path,
      isDir: false,
      kind: "note",
    }),
  );
  if (ev.dataTransfer) ev.dataTransfer.effectAllowed = "copy";
}

function showMenu(ev: MouseEvent, n: NoteIndex) {
  menu.x = ev.clientX;
  menu.y = ev.clientY;
  menu.target = n;
  menu.visible = true;
}

async function onMenuSelect(key: string) {
  menu.visible = false;
  const n = menu.target;
  if (!n) return;
  if (key === "ai-add") {
    addNoteToAi(n);
  } else if (key === "open") {
    await openNote(n);
  } else if (key === "delete") {
    if (!(await ui.confirm(tf("fe.confirmDel", { name: n.title }), { title: t("fe.delete"), danger: true }))) return;
    try {
      await api.deletePath(n.path);
      editor.removePath(n.path);
      await indexStore.rebuild();
      await vault.refreshParents(n.path);
    } catch (e) {
      ui.notify(String(e), "error");
    }
  }
}
</script>

<style scoped>
.nl-panel {
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.nl-count {
  margin-left: auto;
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
}
.nl-tool-btn {
  width: 22px;
  height: 22px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.nl-tool-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.nl-tool-btn:active {
  transform: scale(0.94);
}
.nl-filter {
  position: relative;
  padding: 6px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.nl-filter-input {
  width: 100%;
  height: 24px;
  padding-right: 22px;
  font-size: var(--font-ui-size);
}
.nl-filter-x {
  position: absolute;
  right: 12px;
  top: 50%;
  transform: translateY(-50%);
  width: 18px;
  height: 18px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-faint);
}
.nl-filter-x:hover {
  color: var(--text-normal);
  background: var(--background-modifier-hover);
}
.nl-list {
  flex: 1;
  overflow-y: auto;
  padding: 4px 6px;
  contain: strict;
}
.nl-spacer {
  position: relative;
  width: 100%;
}
.nl-window {
  position: absolute;
  left: 0;
  right: 0;
  top: 0;
  will-change: transform;
}
.nl-group-row {
  height: 26px;
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 0 5px;
  border-radius: var(--radius-s);
  color: var(--text-faint);
  cursor: pointer;
  user-select: none;
  transition: background var(--anim-hover), color var(--anim-hover);
}
.nl-group-row:hover {
  background: var(--background-modifier-hover);
  color: var(--text-muted);
}
.nl-group-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.03em;
}
.nl-group-cnt {
  flex-shrink: 0;
  font-size: 10px;
  opacity: 0.75;
}
.nl-item {
  height: 26px;
  gap: 6px;
  padding-left: 14px;
}
.nl-icon {
  color: var(--text-faint);
  flex-shrink: 0;
}
.nl-title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--font-ui-size);
}
.nl-item.is-active .nl-title {
  color: var(--text-accent);
}
.nl-ai-btn {
  opacity: 0;
  width: 20px;
  height: 20px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--interactive-accent);
  flex-shrink: 0;
  transition: opacity var(--anim-hover), background var(--anim-hover), transform var(--anim-press);
}
.nl-item:hover .nl-ai-btn {
  opacity: 1;
}
.nl-ai-btn:hover {
  background: var(--background-modifier-hover);
}
.nl-ai-btn:active {
  transform: scale(0.94);
}
@media (hover: none) {
  .nl-ai-btn {
    opacity: 1;
  }
  .nl-ai-btn:active,
  .nl-tool-btn:active {
    transform: none;
  }
}
.nl-date {
  flex-shrink: 0;
  color: var(--text-faint);
  font-size: 10px;
}
.nl-empty {
  color: var(--text-faint);
  text-align: center;
  padding: 24px 10px;
  font-size: var(--font-ui-size);
  white-space: pre-wrap;
}
</style>
