<template>
  <div class="ft-children" role="group">
    <div v-for="item in displayItems" :key="item.key" class="ft-item">
      <!-- 目录（支持仿 IDEA 紧凑合并单子目录链，如 src/main/java） -->
      <template v-if="item.isDir">
        <div
          class="emd-tree-item ft-row is-dir"
          role="treeitem"
          :data-tree-path="item.leaf.path"
          :data-tree-chain="item.chain.join('|')"
          :aria-expanded="!!vault.expanded[item.leaf.path]"
          :aria-selected="!!vault.multiSelected[item.leaf.path]"
          :class="{
            'is-build': item.isBuild,
            'is-focused': item.chain.includes(vault.focusedTreePath) && editor.activePath !== vault.focusedTreePath,
            'is-located': item.chain.includes(vault.flashTreePath),
            'is-multi-selected': !!vault.multiSelected[item.leaf.path],
            ['vcs-dir-' + vcsClass(vault.vcsDirStatus[item.leaf.path])]: !!vault.vcsDirStatus[item.leaf.path],
          }"
          :style="{ paddingLeft: 6 + depth * 14 + 'px' }"
          :title="dirTitle(item.leaf.path)"
          draggable="true"
          @dragstart="onDragStart($event, item.leaf)"
          @click="onDirClick(item, $event)"
          @contextmenu.prevent="emitMenu($event, item.leaf)"
        >
          <Icon
            :name="vault.expanded[item.leaf.path] ? 'chevron-down' : 'chevron-right'"
            :size="12"
          />
          <span class="ft-name">
            <template v-if="item.segments.length > 1">
              <template v-for="(seg, idx) in item.segments" :key="idx">
                <span v-if="idx > 0" class="ft-compact-sep">/</span><span>{{ seg }}</span>
              </template>
            </template>
            <template v-else>{{ item.label }}</template>
          </span>
          <span
            v-if="vault.vcsDirStatus[item.leaf.path] && !vault.multiSelected[item.leaf.path]"
            class="ft-dir-dot"
            :class="'is-' + vcsClass(vault.vcsDirStatus[item.leaf.path])"
            :title="'含未提交变更（' + vcsLabel(vault.vcsDirStatus[item.leaf.path]) + '）'"
          />
          <span v-if="vault.multiSelected[item.leaf.path]" class="ft-check-badge">
            <Icon name="check" :size="12" />
          </span>
        </div>
        <FileTree
          v-if="vault.expanded[item.leaf.path]"
          :dir="item.leaf.path"
          :depth="depth + 1"
          @menu="(e: unknown, entry: FsEntry) => emitMenu(e as MouseEvent, entry)"
          @open="(p: string) => emit('open', p)"
        />
      </template>

      <!-- 文件 -->
      <div
        v-else
        class="emd-tree-item ft-row"
        role="treeitem"
        :data-tree-path="item.entry.path"
        :aria-selected="isActive(item.entry) || !!vault.multiSelected[item.entry.path]"
        :class="{
          'is-active': isActive(item.entry),
          'is-located': vault.flashTreePath === item.entry.path,
          'is-multi-selected': !!vault.multiSelected[item.entry.path],
          ['vcs-' + vcsClass(vault.vcsFiles[item.entry.path])]: !!vault.vcsFiles[item.entry.path],
        }"
        :style="{ paddingLeft: 6 + depth * 14 + 'px' }"
        :title="fileTitle(item.entry.path)"
        draggable="true"
        @dragstart="onDragStart($event, item.entry)"
        @click="openEntry(item.entry, $event)"
        @contextmenu.prevent="emitMenu($event, item.entry)"
      >
        <Icon :name="iconFor(item.entry)" :size="14" class="ft-fileicon" />
        <span class="ft-name">{{ item.entry.name }}</span>
        <span
          v-if="vault.vcsFiles[item.entry.path] && !vault.multiSelected[item.entry.path]"
          class="ft-vcs-tag"
          :class="'is-' + vcsClass(vault.vcsFiles[item.entry.path])"
        >
          {{ vcsShort(vault.vcsFiles[item.entry.path]) }}
        </span>
        <span v-if="vault.multiSelected[item.entry.path]" class="ft-check-badge">
          <Icon name="check" :size="12" />
        </span>
      </div>
    </div>

    <!-- 已删除文件（磁盘已不存在但 VCS 记录为 D/!，按 IDEA 风格以删除线 + D 徽标直观显示） -->
    <div
      v-for="del in deletedItems"
      :key="'del:' + del.path"
      class="emd-tree-item ft-row vcs-d"
      role="treeitem"
      :data-tree-path="del.path"
      :style="{ paddingLeft: 6 + depth * 14 + 'px' }"
      :title="`${del.path}（已删除，右键可还原）`"
      @contextmenu.prevent="emitDeletedMenu($event, del)"
    >
      <Icon :name="iconForFile(del.name)" :size="14" class="ft-fileicon" />
      <span class="ft-name">{{ del.name }}</span>
      <span class="ft-vcs-tag is-d">D</span>
    </div>

    <!-- 展开后无内容/加载失败时给出提示，避免「箭头翻了但什么都没有」被误认为展不开 -->
    <div
      v-if="loadState === 'error'"
      class="ft-hint ft-hint-retry"
      :style="{ paddingLeft: 6 + depth * 14 + 'px' }"
      @click="load"
    >
      {{ t("fe.loadFail") }}
    </div>
    <div
      v-else-if="loadState === 'ok' && displayItems.length === 0"
      class="ft-hint"
      :style="{ paddingLeft: 6 + depth * 14 + 'px' }"
    >
      {{ t("fe.emptyDir") }}
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import Icon from "../common/Icon.vue";
import { useVaultStore } from "../../stores/vault";
import { useUiStore } from "../../stores/ui";
import { useEditorStore } from "../../stores/editor";
import { useSettingsStore } from "../../stores/settings";
import { BUILD_DIRS, iconForFile, isTextEditable } from "../../lib/filetypes";
import { t } from "../../i18n";
import type { FsEntry } from "../../types";

const props = withDefaults(defineProps<{ dir: string; depth?: number }>(), {
  depth: 0,
});
const emit = defineEmits<{
  menu: [event: MouseEvent, entry: FsEntry];
  open: [path: string];
}>();

const vault = useVaultStore();
const ui = useUiStore();
const editor = useEditorStore();
const settingsStore = useSettingsStore();
const loadState = ref<"loading" | "ok" | "error">("loading");

type DisplayItem =
  | {
      key: string;
      isDir: true;
      leaf: FsEntry;
      label: string;
      segments: string[];
      chain: string[];
      isBuild: boolean;
    }
  | {
      key: string;
      isDir: false;
      entry: FsEntry;
    };

function visibleChildrenOf(dir: string): FsEntry[] {
  const raw = vault.dirCache[dir];
  if (!raw) return [];
  const settings = settingsStore.data;
  if (dir === "") {
    const jotDir = (settings.jot_dir || "jots").replace(/^\/+|\/+$/g, "");
    const dailyDir = (settings.daily_dir || "daily").replace(/^\/+|\/+$/g, "");
    return raw.filter(
      (e) => e.name !== jotDir && e.name !== dailyDir && e.name !== ".easyide" && e.kind !== "graph",
    );
  }
  return raw.filter((e) => e.kind !== "graph");
}

const displayItems = computed<DisplayItem[]>(() => {
  const list = visibleChildrenOf(props.dir);
  const compact = vault.compactDirs;
  const out: DisplayItem[] = [];
  for (const e of list) {
    if (!e.is_dir) {
      out.push({ key: e.path, isDir: false, entry: e });
      continue;
    }
    const isBuild = BUILD_DIRS.has(e.name);
    if (!compact || isBuild) {
      out.push({
        key: e.path,
        isDir: true,
        leaf: e,
        label: e.name,
        segments: [e.name],
        chain: [e.path],
        isBuild,
      });
      continue;
    }
    // 仿 IDEA Compact Middle Packages：沿唯一子目录链向内折叠展示
    let cur = e;
    const segments = [e.name];
    const chain = [e.path];
    while (segments.length < 8) {
      const sub = vault.dirCache[cur.path];
      if (!sub) break;
      const vis = sub.filter((x) => x.kind !== "graph");
      if (vis.length === 1 && vis[0].is_dir && !BUILD_DIRS.has(vis[0].name)) {
        cur = vis[0];
        segments.push(cur.name);
        chain.push(cur.path);
      } else {
        break;
      }
    }
    out.push({
      key: e.path,
      isDir: true,
      leaf: cur,
      label: segments.join("/"),
      segments,
      chain,
      isBuild: false,
    });
  }
  return out;
});

onMounted(() => {
  void load();
});

async function load() {
  if (vault.dirCache[props.dir]) {
    loadState.value = "ok";
    return;
  }
  loadState.value = "loading";
  try {
    await vault.loadDir(props.dir);
    loadState.value = "ok";
  } catch {
    loadState.value = "error";
  }
}

function iconFor(e: FsEntry): string {
  return iconForFile(e.name);
}

function isActive(e: FsEntry): boolean {
  return e.path === editor.activePath && ui.view === "editor";
}

function onDirClick(item: { leaf: FsEntry; chain: string[] }, ev?: MouseEvent) {
  if (ev?.ctrlKey || ev?.metaKey) {
    vault.toggleMultiSelect(item.leaf.path);
    return;
  }
  vault.clearMultiSelect();
  vault.focusedTreePath = item.leaf.path;
  vault.toggleChainExpand(item.chain);
}

function openEntry(e: FsEntry, ev?: MouseEvent) {
  if (ev?.ctrlKey || ev?.metaKey) {
    vault.toggleMultiSelect(e.path);
    return;
  }
  vault.clearMultiSelect();
  vault.focusedTreePath = e.path;
  if (e.kind === "md") {
    if (editor.isDirty) void editor.save();
    emit("open", e.path);
    ui.view = "editor";
  } else if (e.kind === "canvas") {
    if (editor.isDirty) void editor.save();
    ui.canvasPath = e.path;
    ui.view = "canvas";
  } else if (e.kind === "graph") {
    if (editor.isDirty) void editor.save();
    ui.graphPath = e.path;
    ui.view = "graph";
  } else if (e.kind === "image") {
    ui.imagePreview = e.path;
  } else if (e.kind === "other" && isTextEditable(e.path)) {
    if (editor.isDirty) void editor.save();
    emit("open", e.path);
    ui.view = "editor";
  }
}

const deletedItems = computed(() => vault.vcsDeletedByDir[props.dir] ?? []);

function vcsClass(st?: string): string {
  if (!st) return "";
  if (st === "A") return "a";
  if (st === "?") return "u";
  if (st === "D") return "d";
  if (st === "C") return "c";
  return "m";
}

function vcsShort(st?: string): string {
  if (!st) return "";
  return st === "?" ? "U" : st;
}

function vcsLabel(st?: string): string {
  if (st === "A") return "新增";
  if (st === "?") return "未纳入版本控制";
  if (st === "D") return "已删除";
  if (st === "C") return "冲突";
  if (st === "R") return "重命名";
  return "已修改";
}

function fileTitle(path: string): string {
  const st = vault.vcsFiles[path];
  return st ? `${path} [${vcsLabel(st)}]` : path;
}

function dirTitle(path: string): string {
  const st = vault.vcsDirStatus[path];
  return st ? `${path} [目录内含${vcsLabel(st)}文件]` : path;
}

function emitDeletedMenu(ev: MouseEvent, del: { name: string; path: string }) {
  ev.stopPropagation();
  emit("menu", ev, {
    name: del.name,
    path: del.path,
    is_dir: false,
    kind: "other",
  });
}

function emitMenu(ev: MouseEvent, entry: FsEntry) {
  ev.stopPropagation();
  emit("menu", ev, entry);
}

function onDragStart(ev: DragEvent, entry: FsEntry) {
  const multi = vault.multiCount > 1 && vault.multiSelected[entry.path];
  const payload = multi
    ? Object.keys(vault.multiSelected).map((p) => ({
        name: p.split("/").pop() || p,
        path: p,
        isDir: !!vault.dirCache[p],
        kind: vault.dirCache[p] ? "dir" : p.toLowerCase().endsWith(".md") ? "note" : "code",
      }))
    : {
        name: entry.name,
        path: entry.path,
        isDir: entry.is_dir,
        kind: entry.is_dir ? "dir" : entry.kind === "md" ? "note" : "code",
      };
  ev.dataTransfer?.setData("application/x-easyide-path", JSON.stringify(payload));
  if (ev.dataTransfer) ev.dataTransfer.effectAllowed = "copy";
}
</script>

<style scoped>
.ft-row {
  gap: 5px;
  font-size: var(--font-ui-size);
  transition: background var(--anim-hover), transform var(--anim-press);
}
.ft-row:active {
  transform: scale(0.98);
}
@media (hover: none) {
  .ft-row:active {
    transform: none;
  }
}
.ft-row.is-dir {
  font-weight: 600;
}
.ft-row.is-focused {
  background: var(--background-modifier-hover);
  color: var(--text-accent);
}
.ft-row.is-located {
  box-shadow: inset 0 0 0 1px var(--interactive-accent);
  background: var(--interactive-accent-hover-alt);
}
.ft-compact-sep {
  color: var(--text-faint);
  margin: 0 1px;
  font-weight: 400;
}
.ft-fileicon {
  color: var(--text-faint);
  flex-shrink: 0;
}
.ft-hint {
  height: var(--list-item-height);
  display: flex;
  align-items: center;
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
}
.ft-hint-retry {
  color: var(--text-muted);
  cursor: pointer;
}
.ft-hint-retry:hover {
  color: var(--text-normal);
}
.ft-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ft-row.is-build {
  opacity: 0.55;
}
/* IDEA 风格文件状态着色（修改蓝 / 新增绿 / 未跟踪棕红 / 冲突红 / 删除灰） */
.ft-row.vcs-m .ft-name,
.ft-row.vcs-dir-m .ft-name {
  color: var(--vcs-modified);
}
.ft-row.vcs-a .ft-name,
.ft-row.vcs-dir-a .ft-name {
  color: var(--vcs-added);
}
.ft-row.vcs-u .ft-name,
.ft-row.vcs-dir-u .ft-name {
  color: var(--vcs-untracked);
}
.ft-row.vcs-c .ft-name,
.ft-row.vcs-dir-c .ft-name {
  color: var(--vcs-conflict);
  font-weight: 600;
}
.ft-row.vcs-d .ft-name {
  color: var(--vcs-deleted);
  text-decoration: line-through;
  opacity: 0.78;
}
.ft-row.vcs-dir-d .ft-name {
  color: var(--vcs-deleted);
}
.ft-vcs-tag {
  margin-left: auto;
  flex-shrink: 0;
  font-family: var(--font-mono);
  font-size: 11px;
  font-weight: 700;
  padding: 0 4px;
  border-radius: 3px;
  line-height: 16px;
}
.ft-vcs-tag.is-m {
  color: var(--vcs-modified);
}
.ft-vcs-tag.is-a {
  color: var(--vcs-added);
}
.ft-vcs-tag.is-u {
  color: var(--vcs-untracked);
}
.ft-vcs-tag.is-d {
  color: var(--vcs-deleted);
}
.ft-vcs-tag.is-c {
  color: var(--vcs-conflict);
}
.ft-dir-dot {
  margin-left: auto;
  flex-shrink: 0;
  width: 6px;
  height: 6px;
  border-radius: 50%;
}
.ft-dir-dot.is-m {
  background: var(--vcs-modified);
}
.ft-dir-dot.is-a {
  background: var(--vcs-added);
}
.ft-dir-dot.is-u {
  background: var(--vcs-untracked);
}
.ft-dir-dot.is-d {
  background: var(--vcs-deleted);
}
.ft-dir-dot.is-c {
  background: var(--vcs-conflict);
}
.ft-row.is-multi-selected {
  background: var(--interactive-accent-hover-alt) !important;
  border-left: 3px solid var(--interactive-accent);
  padding-left: 4px !important;
}
.ft-row.is-multi-selected .ft-name {
  color: var(--text-accent);
  font-weight: 600;
}
.ft-check-badge {
  margin-left: auto;
  flex-shrink: 0;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: var(--interactive-accent);
  color: var(--text-on-accent);
  display: flex;
  align-items: center;
  justify-content: center;
  font-weight: 700;
}
</style>
