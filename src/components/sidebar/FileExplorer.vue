<template>
  <div
    class="file-explorer"
    tabindex="0"
    @keydown="onExplorerKeydown"
    @contextmenu.prevent="showMenu($event, null)"
  >
    <!-- 仿 IDEA Project 工具窗顶栏：定位当前文件 / 始终定位 / 紧凑空目录 / 筛选 / 全部折叠 / 刷新 -->
    <div class="emd-panel-header fe-header">
      <span class="fe-title" :title="vault.root">{{ vaultName }}</span>
      <div class="fe-tools">
        <button
          class="fe-tool-btn"
          :disabled="!editor.activePath"
          :title="t('fe.locate')"
          @click="locateActive(true)"
        >
          <Icon name="crosshair" :size="13" />
        </button>
        <button
          class="fe-tool-btn"
          :class="{ 'is-on': vault.alwaysSelectOpened }"
          :aria-pressed="vault.alwaysSelectOpened"
          :title="t('fe.alwaysLocate')"
          @click="vault.toggleAlwaysSelect()"
        >
          <Icon name="locate-fixed" :size="13" />
        </button>
        <button
          class="fe-tool-btn"
          :class="{ 'is-on': vault.compactDirs }"
          :aria-pressed="vault.compactDirs"
          :title="t('fe.compactDirs')"
          @click="vault.toggleCompactDirs()"
        >
          <Icon name="layers" :size="13" />
        </button>
        <button
          class="fe-tool-btn"
          :class="{ 'is-on': filterOpen }"
          :aria-pressed="filterOpen"
          :title="t('fe.filterBtn')"
          @click="toggleFilter"
        >
          <Icon name="search" :size="13" />
        </button>
        <button class="fe-tool-btn" :title="t('fe.collapseAll')" @click="collapseAll">
          <Icon name="chevrons-up" :size="13" />
        </button>
        <button class="fe-tool-btn" :title="t('fe.refresh')" @click="refreshTree">
          <Icon name="refresh-cw" :size="12" />
        </button>
      </div>
    </div>

    <!-- 仿 IDEA 项目树快速筛选条 -->
    <div v-if="filterOpen" class="fe-filter-bar">
      <Icon name="search" :size="12" class="fe-filter-icon" />
      <input
        ref="filterInputRef"
        v-model="filterQuery"
        type="text"
        class="fe-filter-input"
        :placeholder="t('fe.filter')"
        @keydown.down.prevent="moveFilterCursor(1)"
        @keydown.up.prevent="moveFilterCursor(-1)"
        @keydown.enter.prevent="pickFilterSelected"
        @keydown.esc.stop.prevent="closeFilter"
      />
      <button v-if="filterQuery" class="fe-filter-clear" @click="filterQuery = ''">
        <Icon name="x" :size="11" />
      </button>
    </div>

    <!-- 多选快捷操作条：Ctrl+Click 选中多个文件/目录后可一键加入 AI 对话或打包批次 -->
    <div v-if="vault.multiCount > 0" class="fe-multi-bar">
      <span class="fe-multi-cnt">已选 {{ vault.multiCount }} 项</span>
      <button class="fe-multi-btn is-accent" title="将已选文件/目录加入右侧 AI 对话上下文" @click="addMultiToAi">
        <Icon name="zap" :size="11" /> 加入 AI
      </button>
      <button class="fe-multi-btn" @click="addMultiToBatch">
        <Icon name="archive" :size="11" /> 批次
      </button>
      <button class="fe-multi-btn" title="取消多选" @click="vault.clearMultiSelect()">
        <Icon name="x" :size="11" />
      </button>
    </div>

    <!-- 筛选命中列表（走 Rust 全量索引毫秒级模糊匹配，未展开深层目录也可直达） -->
    <div v-if="filterOpen && filterQuery.trim()" class="fe-tree fe-filter-list">
      <div
        v-for="(hit, idx) in filterHits"
        :key="hit.path"
        class="emd-tree-item fe-filter-row"
        :class="{ 'is-active': idx === filterCursor }"
        :title="hit.path"
        draggable="true"
        @dragstart="onFilterDragStart($event, hit)"
        @mouseenter="filterCursor = idx"
        @click="openFilteredHit(hit.path)"
        @contextmenu.prevent="showMenu($event, { name: hit.name, path: hit.path, is_dir: false, kind: hit.path.toLowerCase().endsWith('.md') ? 'md' : 'other' })"
      >
        <Icon :name="iconForFile(hit.name)" :size="14" class="fe-filter-ficon" />
        <span class="fe-filter-name">{{ hit.name }}</span>
        <span class="fe-filter-dir">{{ dirOfPath(hit.path) }}</span>
      </div>
      <div v-if="!filterHits.length" class="fe-filter-empty">{{ t("ed.citeEmpty") }}</div>
    </div>

    <!-- 常规目录树 -->
    <div v-else ref="treeScrollEl" class="fe-tree" @click.self="vault.focusedTreePath = ''">
      <FileTree dir="" @menu="showMenu" @open="openNoteFile" />
    </div>

    <!-- 右键菜单（通用下拉组件） -->
    <DropdownMenu
      :open="menu.visible"
      :x="menu.x"
      :y="menu.y"
      :items="menuItems"
      @select="onMenuSelect"
      @close="menu.visible = false"
    />

    <InputDialog
      v-if="dialog.mode !== 'none'"
      :title="dialogTitle"
      :initial="dialog.initial"
      :placeholder="dialog.placeholder"
      @confirm="onDialogConfirm"
      @cancel="dialog.mode = 'none'"
    />
  </div>
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onMounted, onUnmounted, reactive, ref, watch } from "vue";
import Icon from "../common/Icon.vue";
import DropdownMenu, { type DropItem } from "../common/DropdownMenu.vue";
import FileTree from "./FileTree.vue";

const InputDialog = defineAsyncComponent(() => import("../common/InputDialog.vue"));
import { useVaultStore } from "../../stores/vault";
import { useEditorStore } from "../../stores/editor";
import { useUiStore } from "../../stores/ui";
import { useAgentStore } from "../../stores/agent";
import { iconForFile, isTextEditable } from "../../lib/filetypes";
import { api } from "../../ipc/tauri";
import { t, tf } from "../../i18n";
import type { BuildTarget, CodeFileHit, FsEntry } from "../../types";

const vault = useVaultStore();
const editor = useEditorStore();
const ui = useUiStore();
const agent = useAgentStore();

const treeScrollEl = ref<HTMLElement>();
const filterOpen = ref(false);
const filterQuery = ref("");
const filterInputRef = ref<HTMLInputElement>();
const filterHits = ref<CodeFileHit[]>([]);
const filterCursor = ref(0);
let filterTimer: ReturnType<typeof setTimeout> | null = null;
let filterSeq = 0;

const vaultName = computed(() => {
  const segs = vault.root.replace(/\\/g, "/").replace(/\/+$/, "").split("/");
  return segs[segs.length - 1] || t("ab.code");
});

function toggleFilter() {
  filterOpen.value = !filterOpen.value;
  if (filterOpen.value) {
    void nextTick(() => filterInputRef.value?.focus());
  } else {
    filterQuery.value = "";
    filterHits.value = [];
  }
}

function closeFilter() {
  filterOpen.value = false;
  filterQuery.value = "";
  filterHits.value = [];
}

function dirOfPath(p: string): string {
  const i = p.lastIndexOf("/");
  return i > 0 ? p.slice(0, i) : "";
}

function sendPathsToAi(paths: string[], singleIsDir?: boolean) {
  const items = paths.map((p) => {
    const name = p.split("/").pop() || p;
    const isDir = paths.length === 1 && singleIsDir !== undefined ? singleIsDir : !!vault.dirCache[p];
    const kind: "code" | "note" | "dir" = isDir ? "dir" : p.toLowerCase().endsWith(".md") ? "note" : "code";
    return { name, path: p, isDir, kind };
  });
  agent.attachFiles(items);
  ui.notify(`已将 ${items.length} 项加入 AI 对话上下文`, "success");
}

function addMultiToAi() {
  const paths = Object.keys(vault.multiSelected);
  if (!paths.length) return;
  sendPathsToAi(paths);
  vault.clearMultiSelect();
}

function onFilterDragStart(ev: DragEvent, hit: CodeFileHit) {
  ev.dataTransfer?.setData(
    "application/x-easyide-path",
    JSON.stringify({
      name: hit.name,
      path: hit.path,
      isDir: false,
      kind: hit.path.toLowerCase().endsWith(".md") ? "note" : "code",
    }),
  );
}

watch(filterQuery, (q) => {
  if (filterTimer) clearTimeout(filterTimer);
  const trimmed = q.trim();
  if (!trimmed) {
    filterHits.value = [];
    filterCursor.value = 0;
    return;
  }
  const seq = ++filterSeq;
  filterTimer = setTimeout(async () => {
    try {
      const hits = await api.codeFileSearch(trimmed, 60);
      if (seq === filterSeq) {
        filterHits.value = hits;
        filterCursor.value = 0;
      }
    } catch {
      if (seq === filterSeq) filterHits.value = [];
    }
  }, 80);
});

function moveFilterCursor(dir: 1 | -1) {
  const n = filterHits.value.length;
  if (!n) return;
  filterCursor.value = (filterCursor.value + dir + n) % n;
}

function pickFilterSelected() {
  const hit = filterHits.value[filterCursor.value];
  if (hit) void openFilteredHit(hit.path);
}

async function openFilteredHit(path: string) {
  closeFilter();
  if (path.toLowerCase().endsWith(".canvas")) {
    ui.canvasPath = path;
    ui.view = "canvas";
  } else if (isTextEditable(path) || path.toLowerCase().endsWith(".md")) {
    await editor.openNote(path);
    ui.view = "editor";
  }
  await vault.locatePath(path, { flash: true });
}

function locateActive(flash = true) {
  if (!editor.activePath) return;
  if (filterOpen.value) closeFilter();
  void vault.locatePath(editor.activePath, { flash });
}

function collapseAll() {
  vault.collapseAll();
  if (treeScrollEl.value) treeScrollEl.value.scrollTop = 0;
}

/** 滚动项目树使目标节点可见（已在视口舒适区内则不抖动） */
function scrollTreeToPath(targetPath: string) {
  const wrap = treeScrollEl.value;
  if (!wrap || !targetPath) return;
  const escaped = CSS.escape(targetPath);
  let el = wrap.querySelector<HTMLElement>(`[data-tree-path="${escaped}"]`);
  if (!el) {
    // 目标可能是紧凑单链中的中间某层目录（如从面包屑点击了 src）
    const candidates = wrap.querySelectorAll<HTMLElement>("[data-tree-chain]");
    for (const c of candidates) {
      const chain = (c.dataset.treeChain || "").split("|");
      if (chain.includes(targetPath)) {
        el = c;
        break;
      }
    }
  }
  if (!el) return;
  const wr = wrap.getBoundingClientRect();
  const er = el.getBoundingClientRect();
  if (er.top >= wr.top + 24 && er.bottom <= wr.bottom - 24) return;
  el.scrollIntoView({ block: "center", behavior: "instant" as ScrollBehavior });
}

// 响应 locatePath 触发的滚动请求（等 Vue 将新展开的子树挂载完毕后精准定位）
watch(
  () => vault.revealSeq,
  async () => {
    await nextTick();
    requestAnimationFrame(() => scrollTreeToPath(vault.focusedTreePath));
  },
);

// 仿 IDEA Always Select Opened File：切换活动文件时自动在左侧树展开定位
watch(
  () => editor.activePath,
  (path) => {
    if (!path || !vault.alwaysSelectOpened) return;
    if (ui.leftVisible && ui.leftTab === "code") {
      void vault.locatePath(path, { flash: false });
    }
  },
  { immediate: true },
);

const menu = reactive({
  visible: false,
  x: 0,
  y: 0,
  entry: null as FsEntry | null,
  mode: "root" as "root" | "targets" | "goals" | "vcs",
  builds: [] as BuildTarget[],
  target: null as BuildTarget | null,
  items: [] as DropItem[],
});

const dialog = reactive({
  mode: "none" as "none" | "file" | "folder" | "rename" | "build" | "vcs-commit",
  parent: null as string | null,
  entry: null as FsEntry | null,
  initial: "",
  placeholder: "",
  vcsAction: "commit" as "commit" | "commit_push",
  vcsTargets: [] as string[],
});

const dialogTitle = computed(() => {
  if (dialog.mode === "file") return tf("fe.newFileIn", { dir: dialog.parent || t("fe.rootDir") });
  if (dialog.mode === "folder") return tf("fe.newFolderIn", { dir: dialog.parent || t("fe.rootDir") });
  if (dialog.mode === "rename") return t("fe.rename");
  if (dialog.mode === "build") return t("bcmd.customPrompt");
  return dialog.vcsAction === "commit_push" ? "提交并推送" : "提交更改";
});

function onDialogConfirm(val: string) {
  const m = dialog.mode;
  if (m === "file") void confirmNewFile(val);
  else if (m === "folder") void confirmNewFolder(val);
  else if (m === "rename") void confirmRename(val);
  else if (m === "build") void confirmBuildCustom(val);
  else if (m === "vcs-commit") void confirmVcsCommit(val);
}

const menuItems = computed(() => menu.items);

async function refreshRootMenu() {
  const m = await import("../../lib/treeMenus");
  menu.items = m.buildRootMenuItems({
    entry: menu.entry,
    builds: menu.builds,
    vcsKind: vault.vcsKind,
    vcsBranch: vault.vcsBranch,
    multiCount: vault.multiCount,
    multiSelected: vault.multiSelected,
  });
}

function onExplorerKeydown(ev: KeyboardEvent) {
  if (!(ev.ctrlKey || ev.metaKey) || ev.altKey || ev.key.toLowerCase() !== "v") return;
  const tag = (ev.target as HTMLElement | null)?.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA") return;
  ev.preventDefault();
  ev.stopPropagation();
  void import("../../lib/treePaste").then((m) => m.pasteExternalFilesToTree());
}

const closeMenu = () => (menu.visible = false);
onMounted(() => {
  window.addEventListener("pointerdown", closeMenu);
});
onUnmounted(() => {
  if (filterTimer) clearTimeout(filterTimer);
  window.removeEventListener("pointerdown", closeMenu);
});

async function showMenu(ev: MouseEvent, entry: FsEntry | null) {
  menu.x = ev.clientX;
  menu.y = ev.clientY;
  menu.entry = entry;
  menu.mode = "root";
  menu.target = null;
  menu.builds = [];
  await refreshRootMenu();
  menu.visible = true;
  try {
    menu.builds = await api.buildDetect(entry ? entry.path : null);
    if (menu.visible && menu.mode === "root") {
      await refreshRootMenu();
    }
  } catch {
    menu.builds = [];
  }
}

async function onMenuSelect(key: string) {
  const e = menu.entry;
  if (key === "vcs-menu") {
    const m = await import("../../lib/treeMenus");
    menu.items = m.vcsSubMenuItems(vault.vcsKind === "svn", !!e && !e.is_dir, !!e);
    menu.mode = "vcs";
    return;
  }
  if (key.startsWith("vcs:")) {
    menu.visible = false;
    const act = key.slice(4);
    if (act === "panel") {
      ui.leftTab = "vcs";
      ui.leftVisible = true;
      return;
    }
    if (act === "diff") {
      if (e && !e.is_dir) {
        ui.pendingVcsDiffPath = e.path;
        ui.leftTab = "vcs";
        ui.leftVisible = true;
      }
      return;
    }
    const targets =
      act === "update_all"
        ? []
        : e
          ? vault.multiCount > 1 && vault.multiSelected[e.path]
            ? Object.keys(vault.multiSelected)
            : [e.path]
          : [];
    if (act === "commit" || act === "commit_push") {
      dialog.vcsAction = act;
      dialog.vcsTargets = targets;
      dialog.initial = "";
      dialog.placeholder = "请输入提交说明（Commit Message）…";
      dialog.mode = "vcs-commit";
      return;
    }
    void import("../../lib/vcsActions").then((m) => m.runTreeVcsAction(act, targets));
    return;
  }
  if (key === "build-menu") {
    const m = await import("../../lib/treeMenus");
    menu.items = m.buildTargetsMenuItems(menu.builds);
    menu.mode = "targets";
    return;
  }
  if (key.startsWith("build-target:")) {
    const i = Number(key.slice("build-target:".length));
    menu.target = menu.builds[i] ?? null;
    if (menu.target) {
      const m = await import("../../lib/treeMenus");
      menu.items = m.buildGoalMenuItems(menu.target);
      menu.mode = "goals";
    }
    return;
  }
  if (key === "build-back") {
    if (menu.mode === "goals") {
      const m = await import("../../lib/treeMenus");
      menu.items = m.buildTargetsMenuItems(menu.builds);
      menu.mode = "targets";
    } else {
      menu.mode = "root";
      await refreshRootMenu();
    }
    return;
  }
  if (key.startsWith("build-goal:")) {
    menu.visible = false;
    void runBuildGoal(key.slice("build-goal:".length), false);
    return;
  }
  if (key === "build-custom") {
    menu.visible = false;
    dialog.initial = "";
    dialog.placeholder = "";
    dialog.mode = "build";
    return;
  }
  menu.visible = false;
  switch (key) {
    case "ai-add": {
      if (!e) break;
      const multi = vault.multiCount > 1 && vault.multiSelected[e.path];
      const paths = multi ? Object.keys(vault.multiSelected) : [e.path];
      sendPathsToAi(paths, multi ? undefined : e.is_dir);
      break;
    }
    case "new-file":
      dialog.initial = "";
      dialog.placeholder = "";
      dialog.mode = "file";
      dialog.parent = e?.is_dir ? e.path : parentOf(e);
      break;
    case "new-note":
      ui.openNewNote(e?.is_dir ? e.path : parentOf(e));
      break;
    case "new-canvas":
      void vault.newCanvas(e?.is_dir ? e.path : parentOf(e));
      break;
    case "new-folder":
      openFolderDialog(e?.is_dir ? e.path : parentOf(e));
      break;
    case "open-new-win":
      if (e?.is_dir) {
        void import("../../lib/treeMenus").then((m) =>
          m.openDirInNewWindow(vault.root, e.path, e.name),
        );
      }
      break;
    case "reveal":
      try {
        await api.revealInExplorer(e ? e.path : "");
      } catch (err) {
        ui.notify(String(err), "error");
      }
      break;
    case "copy-rel":
      if (e) {
        await vault.copyPathToClipboard(e.path, false);
        ui.notify(t("fe.copied"), "success");
      }
      break;
    case "copy-abs":
      await vault.copyPathToClipboard(e ? e.path : "", true);
      ui.notify(t("fe.copied"), "success");
      break;
    case "pkg-add": {
      if (!e) break;
      const targets =
        vault.multiCount > 1 && vault.multiSelected[e.path]
          ? Object.keys(vault.multiSelected)
          : [e.path];
      void import("../../lib/treeMenus").then((m) => m.treeEnqueuePkgBatch(targets));
      break;
    }
    case "pkg-open":
      ui.openPkg("batch");
      break;
    case "paste-files":
      void import("../../lib/treePaste").then((m) =>
        m.pasteExternalFilesToTree(e?.is_dir ? e.path : parentOf(e)),
      );
      break;
    case "import":
      void import("../../lib/treePaste").then((m) =>
        m.importFilesDialog(e?.is_dir ? e.path : parentOf(e)),
      );
      break;
    case "duplicate":
      if (e) void import("../../lib/treeMenus").then((m) => m.treeDuplicateFile(e));
      break;
    case "batchDelete":
      void import("../../lib/treeMenus").then((m) => m.treeBatchDelete());
      break;
    case "rename":
      dialog.initial = e?.name ?? "";
      dialog.placeholder = "";
      dialog.mode = "rename";
      dialog.entry = e;
      break;
    case "delete":
      if (e) void import("../../lib/treeMenus").then((m) => m.treeDeleteEntry(e));
      break;
  }
}

function addMultiToBatch() {
  void import("../../lib/treeMenus").then((m) => m.treeEnqueuePkgBatch(vault.multiSelectedPaths));
}

function refreshTree() {
  void import("../../lib/treeMenus").then((m) => m.treeRefreshWithNotice());
}

function openFolderDialog(parent: string | null) {
  dialog.initial = "";
  dialog.placeholder = "";
  dialog.mode = "folder";
  dialog.parent = parent;
}

async function openNoteFile(path: string) {
  await editor.openNote(path);
}

function parentOf(entry: FsEntry | null): string | null {
  if (!entry) return null;
  const parts = entry.path.split("/");
  parts.pop();
  return parts.length ? parts.join("/") : null;
}

function confirmNewFolder(name: string) {
  const parent = dialog.parent;
  dialog.mode = "none";
  void import("../../lib/treeMenus").then((m) => m.treeCreateFolder(parent, name));
}

function confirmNewFile(name: string) {
  const parent = dialog.parent;
  dialog.mode = "none";
  void import("../../lib/treeMenus").then((m) => m.treeCreateFile(parent, name));
}

function confirmRename(name: string) {
  const entry = dialog.entry;
  dialog.mode = "none";
  if (entry) void import("../../lib/treeMenus").then((m) => m.treeRenameEntry(entry, name));
}

async function runBuildGoal(goal: string, custom: boolean) {
  const b = menu.target;
  if (!b) return;
  const m = await import("../../lib/treeMenus");
  await m.execTreeBuildGoal(b, goal, custom);
}

async function confirmBuildCustom(goal: string) {
  dialog.mode = "none";
  const g = goal.trim();
  if (!g) return;
  await runBuildGoal(g, true);
}

async function confirmVcsCommit(message: string) {
  dialog.mode = "none";
  const msg = message.trim();
  if (!msg) return;
  const { runTreeVcsAction } = await import("../../lib/vcsActions");
  await runTreeVcsAction(dialog.vcsAction, dialog.vcsTargets, { message: msg });
}
</script>

<style scoped>
.file-explorer {
  display: flex;
  flex-direction: column;
  height: 100%;
  overflow: hidden;
}
.file-explorer:focus {
  outline: none;
}
.fe-header {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 6px 0 10px;
  flex-shrink: 0;
}
.fe-title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 600;
}
.fe-tools {
  display: flex;
  align-items: center;
  gap: 2px;
  flex-shrink: 0;
}
.fe-tool-btn {
  width: 22px;
  height: 22px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.fe-tool-btn:hover:not(:disabled) {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.fe-tool-btn:active:not(:disabled) {
  transform: scale(0.92);
}
@media (hover: none) {
  .fe-tool-btn:active:not(:disabled) {
    transform: none;
  }
}
.fe-tool-btn:disabled {
  opacity: 0.38;
  pointer-events: none;
}
.fe-tool-btn.is-on {
  color: var(--text-accent);
  background: var(--interactive-accent-hover-alt);
}
.fe-filter-bar {
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 4px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  background: var(--background-primary-alt);
  flex-shrink: 0;
}
.fe-filter-icon {
  color: var(--text-faint);
  flex-shrink: 0;
}
.fe-filter-input {
  flex: 1;
  min-width: 0;
  height: 22px;
  padding: 0 4px;
  border: none;
  background: transparent;
  font-size: var(--font-ui-smaller);
}
.fe-filter-clear {
  width: 18px;
  height: 18px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-faint);
}
.fe-filter-clear:hover {
  color: var(--text-normal);
  background: var(--background-modifier-hover);
}
.fe-tree {
  flex: 1;
  overflow-y: auto;
  padding: 4px 6px;
}
.fe-filter-row {
  gap: 6px;
}
.fe-filter-ficon {
  color: var(--text-faint);
  flex-shrink: 0;
}
.fe-filter-name {
  font-size: var(--font-ui-size);
  color: var(--text-normal);
  flex-shrink: 0;
}
.fe-filter-dir {
  margin-left: auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
}
.fe-filter-empty {
  padding: 16px 8px;
  text-align: center;
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
}
.fe-multi-bar {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  background: var(--background-primary-alt);
  flex-shrink: 0;
}
.fe-multi-cnt {
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  margin-right: auto;
}
.fe-multi-btn {
  height: 22px;
  padding: 0 7px;
  border-radius: var(--radius-s);
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.fe-multi-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.fe-multi-btn.is-accent {
  background: var(--interactive-accent-hover-alt);
  color: var(--text-accent);
  font-weight: 600;
}
.fe-multi-btn.is-accent:hover {
  background: var(--interactive-accent);
  color: var(--text-on-accent);
}
.fe-multi-btn:active {
  transform: scale(0.96);
}
@media (hover: none) {
  .fe-multi-btn:active {
    transform: none;
  }
}
</style>
