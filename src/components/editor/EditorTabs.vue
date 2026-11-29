<template>
  <div v-if="editor.tabs.length > 0" class="etabs">
    <!-- 折叠态：单行紧凑条，只显示当前文件 + 数量；支持右键菜单与滚轮切换标签 -->
    <div
      v-if="collapsed"
      class="etabs-bar"
      @mouseenter="showTip($event, editor.activePath)"
      @mouseleave="hideTip"
      @mousedown="hideTip"
      @click="setCollapsed(false)"
      @contextmenu.prevent="showMenu($event, editor.activePath)"
      @wheel.prevent="onBarWheel"
    >
      <Icon :name="iconForFile(editor.activePath)" :size="13" class="etab-icon" />
      <span class="etabs-bar-name">{{ tabLabel(editor.activePath) }}</span>
      <Icon v-if="editor.isPinned(editor.activePath)" name="pin" :size="11" class="etab-pin-icon" />
      <span class="etabs-bar-count">{{ editor.tabs.length }}</span>
      <span class="etabs-bar-hint">{{ t("tab.expand") }}</span>
    </div>

    <!-- 展开态：网格小卡片，一格一个打开的文件；支持固定（Pin）与拖拽排序 -->
    <div v-else ref="gridEl" class="etabs-grid" @wheel.prevent="onWheel" @scroll="hideTip">
      <div
        v-for="(tab, idx) in editor.tabs"
        :key="tab"
        :ref="(el) => setTabEl(tab, el)"
        class="etab"
        :class="{
          'is-active': tab === editor.activePath,
          'is-pinned': editor.isPinned(tab),
          'is-dragging': dragFrom === idx,
          'is-drop-before': dropAt === idx && dragFrom !== null && idx < dragFrom,
          'is-drop-after': dropAt === idx && dragFrom !== null && idx > dragFrom,
        }"
        :draggable="true"
        @mouseenter="showTip($event, tab)"
        @mouseleave="hideTip"
        @mousedown="hideTip"
        @click="editor.activateTab(tab)"
        @auxclick.middle.prevent="editor.closeTab(tab)"
        @contextmenu.prevent="showMenu($event, tab)"
        @dragstart="onDragStart($event, idx)"
        @dragover.prevent="onDragOver($event, idx)"
        @drop.prevent="onDrop($event, idx)"
        @dragend="onDragEnd"
      >
        <Icon :name="iconForFile(tab)" :size="13" class="etab-icon" />
        <span class="etab-name">{{ tabLabel(tab) }}</span>
        <span v-if="editor.tabDirty(tab)" class="etab-dirty" />
        <button
          v-if="editor.isPinned(tab)"
          class="etab-pin"
          :title="t('tab.unpin')"
          @click.stop="editor.togglePin(tab)"
        >
          <Icon name="pin" :size="11" />
        </button>
        <button v-else class="etab-close" :title="t('tab.close')" @click.stop="editor.closeTab(tab)">
          <Icon name="x" :size="11" />
        </button>
      </div>
    </div>

    <div v-if="editor.tabs.length > 0" class="etabs-actions">
      <button
        class="etabs-collapse"
        :title="collapsed ? t('tab.expand') : t('tab.collapse')"
        @click="setCollapsed(!collapsed)"
      >
        <Icon :name="collapsed ? 'chevrons-right' : 'chevrons-left'" :size="12" />
        <span>{{ collapsed ? t("tab.expand") : t("tab.collapse") }}</span>
      </button>
    </div>

    <!-- 单例悬浮文件名提示：悬停标签格时仅展示完整文件名，不展示冗长全路径，零每格 DOM 开销 -->
    <Teleport to="body">
      <Transition name="emd-pop">
        <div v-if="tip.visible" class="etab-tip" role="tooltip" :style="tipStyle">
          {{ tip.text }}
        </div>
      </Transition>
    </Teleport>

    <!-- 仿 IDEA 标签页右键菜单：固定/定位/资源管理器/复制路径/批量关闭 -->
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
import { computed, nextTick, onUnmounted, reactive, ref, watch } from "vue";
import Icon from "../common/Icon.vue";
import DropdownMenu, { type DropItem } from "../common/DropdownMenu.vue";
import { useEditorStore } from "../../stores/editor";
import { useVaultStore } from "../../stores/vault";
import { useUiStore } from "../../stores/ui";
import { api } from "../../ipc/tauri";
import { iconForFile } from "../../lib/filetypes";
import { baseName, tabLabel } from "../../lib/tabLabel";
import { t } from "../../i18n";

const TABS_COLLAPSED_KEY = "easyide-tabs-collapsed";

function loadCollapsed(): boolean {
  try {
    const v = localStorage.getItem(TABS_COLLAPSED_KEY);
    return v === null ? false : v === "1";
  } catch {
    return false;
  }
}

const editor = useEditorStore();
const vault = useVaultStore();
const ui = useUiStore();
const gridEl = ref<HTMLElement>();
const tabEls = new Map<string, HTMLElement>();
/** 标签栏折叠偏好持久化，默认展开显示多标签卡片（符合 IDE 直觉） */
const collapsed = ref(loadCollapsed());

function setCollapsed(v: boolean) {
  collapsed.value = v;
  try {
    localStorage.setItem(TABS_COLLAPSED_KEY, v ? "1" : "0");
  } catch {
    /* 忽略 */
  }
}

const menu = reactive({ visible: false, x: 0, y: 0, path: "" });

// ---- 单例文件名悬浮提示（悬停展示完整文件名而非全路径，跨格平移 0ms 无缝跟随） ----
const tip = reactive({ visible: false, text: "", x: 0, y: 0 });
let tipTimer: ReturnType<typeof setTimeout> | null = null;
let lastTipHideAt = 0;

const tipStyle = computed(() => ({
  left: `${tip.x}px`,
  top: `${tip.y}px`,
}));

function showTip(e: MouseEvent, path: string) {
  if (!path || dragFrom.value !== null || menu.visible) return;
  const name = baseName(path);
  if (!name) return;
  const el = e.currentTarget as HTMLElement | null;
  if (!el) return;
  const r = el.getBoundingClientRect();
  const estW = Math.min(420, Math.max(84, name.length * 8 + 20));
  const x = Math.max(8, Math.min(r.left, window.innerWidth - estW - 8));
  const y = Math.min(r.bottom + 5, window.innerHeight - 32);
  if (tipTimer) {
    clearTimeout(tipTimer);
    tipTimer = null;
  }
  // 刚离开相邻标签格时立即切换，免去反复等待
  const instant = tip.visible || performance.now() - lastTipHideAt < 260;
  if (instant) {
    tip.text = name;
    tip.x = x;
    tip.y = y;
    tip.visible = true;
    return;
  }
  tipTimer = setTimeout(() => {
    tipTimer = null;
    tip.text = name;
    tip.x = x;
    tip.y = y;
    tip.visible = true;
  }, 160);
}

function hideTip() {
  if (tipTimer) {
    clearTimeout(tipTimer);
    tipTimer = null;
  }
  if (tip.visible) {
    tip.visible = false;
    lastTipHideAt = performance.now();
  }
}

onUnmounted(() => {
  if (tipTimer) clearTimeout(tipTimer);
});

function setTabEl(path: string, el: unknown) {
  if (el instanceof HTMLElement) tabEls.set(path, el);
  else tabEls.delete(path);
}

// ---- 拖拽排序 ----
const dragFrom = ref<number | null>(null);
const dropAt = ref<number | null>(null);

function onDragStart(e: DragEvent, idx: number) {
  hideTip();
  dragFrom.value = idx;
  document.body.classList.add("is-resizing");
  if (e.dataTransfer) {
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData("text/plain", String(idx));
  }
}

function onDragOver(e: DragEvent, idx: number) {
  if (dragFrom.value === null) return;
  const el = e.currentTarget as HTMLElement | null;
  if (!el) return;
  const r = el.getBoundingClientRect();
  dropAt.value = e.clientX < r.left + r.width / 2 ? idx : idx + 1;
}

function onDrop(_e: DragEvent, idx: number) {
  const from = dragFrom.value;
  const to = dropAt.value ?? idx;
  if (from !== null) editor.moveTab(from, to);
  clearDrag();
}

function clearDrag() {
  dragFrom.value = null;
  dropAt.value = null;
  document.body.classList.remove("is-resizing");
}

function onDragEnd() {
  clearDrag();
}

const menuItems = computed<DropItem[]>(() => {
  const pinned = editor.isPinned(menu.path);
  return [
    { key: "pin", label: pinned ? t("tab.unpin") : t("tab.pin"), icon: "pin" },
    { key: "sep-0", label: "", separator: true },
    { key: "close", label: t("tab.close"), icon: "x" },
    { key: "closeOthers", label: t("tab.closeOthers") },
    { key: "closeRight", label: t("tab.closeRight") },
    { key: "closeUnmodified", label: t("tab.closeUnmodified") },
    { key: "closeAll", label: t("tab.closeAll") },
    {
      key: "reopenClosed",
      label: "恢复刚关闭的标签",
      icon: "history",
      hint: "Ctrl+Shift+T",
      disabled: editor.closedTabs.length === 0,
    },
    { key: "sep-1", label: "", separator: true },
    { key: "selectInTree", label: t("tab.selectInTree"), icon: "crosshair", hint: "Alt+F1" },
    { key: "reveal", label: t("fe.reveal"), icon: "folder-open" },
    { key: "copyRel", label: t("fe.copyRel"), icon: "copy" },
    { key: "copyAbs", label: t("fe.copyAbs"), icon: "link" },
  ];
});

function showMenu(ev: MouseEvent, path: string) {
  if (!path) return;
  menu.x = ev.clientX;
  menu.y = ev.clientY;
  menu.path = path;
  menu.visible = true;
}

async function onMenuSelect(key: string) {
  menu.visible = false;
  const p = menu.path;
  if (!p) return;
  if (key === "pin") editor.togglePin(p);
  else if (key === "close") await editor.closeTab(p);
  else if (key === "closeOthers") await editor.closeOthers(p);
  else if (key === "closeRight") await editor.closeRight(p);
  else if (key === "closeUnmodified") await editor.closeUnmodified();
  else if (key === "closeAll") await editor.closeAll();
  else if (key === "reopenClosed") {
    const restored = await editor.reopenClosedTab();
    if (restored) ui.notify(`已恢复标签：${baseName(restored)}`, "info");
  } else if (key === "selectInTree") await vault.locatePath(p, { openPanel: true, flash: true });
  else if (key === "reveal") {
    try {
      await api.revealInExplorer(p);
    } catch (e) {
      ui.notify(String(e), "error");
    }
  } else if (key === "copyRel") {
    await vault.copyPathToClipboard(p, false);
    ui.notify(t("fe.copied"), "success");
  } else if (key === "copyAbs") {
    await vault.copyPathToClipboard(p, true);
    ui.notify(t("fe.copied"), "success");
  }
}

/** 活动标签切换后滚入可视区 */
watch(
  [() => editor.activePath, () => editor.tabs.length, collapsed],
  () => {
    if (collapsed.value) return;
    void nextTick(() => {
      const el = tabEls.get(editor.activePath);
      el?.scrollIntoView({
        behavior: "instant" as ScrollBehavior,
        inline: "nearest",
        block: "nearest",
      });
    });
  },
  { immediate: true },
);

/** 滚轮滚动标签网格（复用模板 ref，避免每次滚轮 querySelector） */
function onWheel(e: WheelEvent) {
  gridEl.value?.scrollBy({ top: e.deltaY, left: e.deltaX });
}

/** 折叠态下滚轮快速切换前后标签 */
function onBarWheel(e: WheelEvent) {
  const delta = e.deltaY || e.deltaX;
  if (delta === 0) return;
  editor.cycleTab(delta > 0 ? 1 : -1);
}
</script>

<style scoped>
.etabs {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  background: var(--background-secondary);
  border-bottom: 1px solid var(--background-modifier-border);
  min-height: 0;
}

/* ---- 折叠态：单行紧凑条 ---- */
.etabs-bar {
  flex: 1;
  min-width: 0;
  height: 30px;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 10px;
  cursor: pointer;
  color: var(--text-muted);
  transition: background var(--anim-fast);
}
.etabs-bar:hover {
  background: var(--background-modifier-hover);
}
.etabs-bar-name {
  font-size: var(--font-ui-size);
  color: var(--text-normal);
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.etab-pin-icon {
  color: var(--text-accent);
  flex-shrink: 0;
}
.etabs-bar-count {
  min-width: 16px;
  padding: 0 5px;
  border-radius: 8px;
  background: var(--background-modifier-hover);
  color: var(--text-muted);
  font-size: 10px;
  font-weight: 700;
  text-align: center;
}
.etabs-bar-hint {
  margin-left: auto;
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
}

/* ---- 展开态：网格小卡片（一格一个文件）---- */
.etabs-grid {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-wrap: wrap;
  align-content: flex-start;
  gap: 4px;
  padding: 5px 6px;
  max-height: 108px;
  overflow-y: auto;
  overflow-x: hidden;
  contain: layout style;
}
.etabs-actions {
  flex-shrink: 0;
  padding-right: 6px;
}
.etabs-collapse {
  height: 22px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 0 8px;
  border-radius: var(--radius-s);
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  white-space: nowrap;
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.etabs-collapse:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.etabs-collapse:active {
  transform: scale(0.96);
}
@media (hover: none) {
  .etabs-collapse:active {
    transform: none;
  }
}

.etab {
  display: flex;
  align-items: center;
  gap: 5px;
  height: 24px;
  padding: 0 6px 0 8px;
  min-width: 0;
  max-width: 142px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  border-left: 2px solid var(--background-modifier-border);
  color: var(--text-muted);
  font-size: var(--font-ui-size);
  cursor: pointer;
  user-select: none;
  position: relative;
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press),
    box-shadow var(--anim-hover), opacity var(--anim-fast);
}
.etab:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.etab:active {
  transform: scale(0.97);
}
@media (hover: none) {
  .etab:active {
    transform: none;
  }
}
.etab.is-pinned {
  border-left-color: var(--text-accent);
}
.etab.is-dragging {
  opacity: 0.4;
  cursor: grabbing;
}
.etab.is-drop-before {
  box-shadow: inset 3px 0 0 var(--interactive-accent);
}
.etab.is-drop-after {
  box-shadow: inset -3px 0 0 var(--interactive-accent);
}
body.is-resizing .etab {
  transition: none;
}
/* 当前编辑文件：浅紫底 + 强调紫左条 + 正文深色/亮白字（修复亮色主题下白字叠淡紫底看不清的问题） */
.etab.is-active {
  background: var(--interactive-accent-hover-alt);
  border-color: var(--interactive-accent);
  border-left-width: 2px;
  color: var(--text-normal);
  font-weight: 600;
}
.etab.is-active .etab-icon {
  color: var(--text-accent);
}
.etab.is-active .etab-close {
  color: var(--text-muted);
}
.etab-icon {
  color: var(--text-faint);
  flex-shrink: 0;
}
.etab-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.etab-dirty {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--interactive-accent);
  flex-shrink: 0;
}
.etab-pin,
.etab-close {
  width: 16px;
  height: 16px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  flex-shrink: 0;
  transition: opacity var(--anim-fast), background var(--anim-fast), color var(--anim-fast);
}
.etab-pin {
  color: var(--text-accent);
  opacity: 0.9;
}
.etab-close {
  color: var(--text-faint);
  opacity: 0;
}
.etab:hover .etab-close,
.etab.is-active .etab-close {
  opacity: 1;
}
.etab-pin:hover,
.etab-close:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.etab:not(.is-pinned):hover .etab-dirty {
  display: none;
}
</style>

<style>
.etab-tip {
  position: fixed;
  z-index: var(--z-dropdown);
  max-width: min(460px, calc(100vw - 16px));
  padding: 4px 9px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
  color: var(--text-normal);
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  line-height: 1.35;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  pointer-events: none;
  box-shadow: var(--shadow-l1);
}
</style>
