<template>
  <transition name="emd-fade">
    <div v-if="ui.recentOpen" class="emd-modal-bg" @click.self="close">
      <div class="emd-modal rf-modal" role="dialog" aria-modal="true" aria-label="最近文件">
        <div class="rf-head">
          <div class="rf-title">
            <Icon name="history" :size="14" />
            <span>最近文件与工具窗口</span>
          </div>
          <label class="rf-chk" title="仅显示当前已修改或已打开的标签">
            <input v-model="onlyOpen" type="checkbox" />
            <span>仅看已打开 ({{ editor.tabs.length }})</span>
          </label>
        </div>

        <div class="rf-search-wrap">
          <Icon name="search" :size="13" class="rf-search-ico" />
          <input
            ref="inputRef"
            v-model="query"
            type="text"
            class="rf-search"
            placeholder="输入文件名或窗口名筛选…（←/→ 切栏 · ↑↓ 选择 · Enter 打开）"
            @keydown.down.prevent="move(1)"
            @keydown.up.prevent="move(-1)"
            @keydown.left.prevent="switchCol('tools')"
            @keydown.right.prevent="switchCol('files')"
            @keydown.enter.prevent="chooseSelected"
            @keydown.delete="onDeleteKey"
            @keydown.esc.prevent="close"
          />
          <button v-if="query" class="rf-clear" title="清空" @click="query = ''; inputRef?.focus()">
            <Icon name="x" :size="12" />
          </button>
        </div>

        <div class="rf-cols">
          <!-- 左栏：IDEA 风格工具窗口速跳 -->
          <div class="rf-col rf-col-tools" :class="{ 'is-focus': col === 'tools' }">
            <div class="rf-col-hd">工具窗口</div>
            <div class="rf-list">
              <button
                v-for="(w, i) in filteredTools"
                :key="w.id"
                :id="`rf-t-${i}`"
                class="rf-row"
                :class="{ 'is-selected': col === 'tools' && toolIdx === i }"
                @mousemove="col = 'tools'; toolIdx = i"
                @click="openTool(w.id)"
              >
                <Icon :name="w.icon" :size="13" class="rf-ico" />
                <span class="rf-name">{{ w.label }}</span>
                <span v-if="w.hint" class="rf-hint">{{ w.hint }}</span>
              </button>
            </div>
          </div>

          <!-- 右栏：最近打开的文件（MRU） -->
          <div class="rf-col rf-col-files" :class="{ 'is-focus': col === 'files' }">
            <div class="rf-col-hd">
              <span>最近文件</span>
              <span class="rf-cnt">{{ filteredFiles.length }}</span>
            </div>
            <div class="rf-list">
              <button
                v-for="(f, i) in filteredFiles"
                :key="f.path"
                :id="`rf-f-${i}`"
                class="rf-row"
                :class="{ 'is-selected': col === 'files' && fileIdx === i }"
                :title="f.path"
                @mousemove="col = 'files'; fileIdx = i"
                @click="openFile(f.path)"
              >
                <Icon :name="iconForFile(f.path)" :size="13" class="rf-ico" />
                <span class="rf-name">{{ f.name }}</span>
                <span v-if="f.dirty" class="rf-dirty" title="有未保存修改" />
                <Icon v-if="f.pinned" name="pin" :size="11" class="rf-pin" />
                <span class="rf-dir">{{ f.dir }}</span>
                <span v-if="f.active" class="rf-tag">当前</span>
                <span
                  class="rf-rm"
                  title="从最近记录移除 (Delete)"
                  @click.stop="removeRecent(f.path)"
                >
                  <Icon name="x" :size="11" />
                </span>
              </button>
              <div v-if="filteredFiles.length === 0" class="rf-empty">
                {{ query ? "没有匹配的最近文件" : "暂无最近打开记录" }}
              </div>
            </div>
          </div>
        </div>

        <div class="rf-foot">
          <span>Ctrl+E 最近文件 · Ctrl+Shift+T 恢复刚关闭标签</span>
          <span>←→ 切换栏位 · Del 移除条目 · Esc 关闭</span>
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

interface ToolEntry {
  id: string;
  label: string;
  icon: string;
  hint: string;
}

const TOOLS: ToolEntry[] = [
  { id: "project", label: "项目结构", icon: "folder", hint: "Alt+1" },
  { id: "vcs", label: "版本控制", icon: "git-branch", hint: "Alt+9" },
  { id: "maven", label: "Maven 工具箱", icon: "package", hint: "" },
  { id: "ai", label: "AI 助手", icon: "zap", hint: "Ctrl+I" },
  { id: "outline", label: "代码大纲", icon: "list", hint: "Ctrl+F12" },
  { id: "refs", label: "引用查找", icon: "search", hint: "Alt+F7" },
  { id: "terminal", label: "集成终端", icon: "terminal", hint: "Alt+F12" },
  { id: "output", label: "运行输出", icon: "play", hint: "" },
  { id: "bookmarks", label: "书签列表", icon: "bookmark", hint: "Shift+F11" },
];

const ui = useUiStore();
const editor = useEditorStore();
const inputRef = ref<HTMLInputElement>();
const query = ref("");
const onlyOpen = ref(false);
const col = ref<"files" | "tools">("files");
const fileIdx = ref(0);
const toolIdx = ref(0);

const filteredTools = computed(() => {
  const q = query.value.trim().toLowerCase();
  if (!q) return TOOLS;
  return TOOLS.filter((w) => w.label.toLowerCase().includes(q) || w.id.includes(q));
});

const filteredFiles = computed(() => {
  const q = query.value.trim().toLowerCase();
  const base = onlyOpen.value ? editor.tabs : editor.recentFiles;
  // 把未在 recentFiles 里的已开标签也补齐进去
  const merged = onlyOpen.value
    ? [...base]
    : Array.from(new Set([...base, ...editor.tabs]));
  return merged
    .map((path) => {
      const idx = path.lastIndexOf("/");
      return {
        path,
        name: idx >= 0 ? path.slice(idx + 1) : path,
        dir: idx > 0 ? path.slice(0, idx) : "",
        active: path === editor.activePath,
        dirty: editor.tabDirty(path),
        pinned: editor.isPinned(path),
      };
    })
    .filter((f) => !q || f.name.toLowerCase().includes(q) || f.path.toLowerCase().includes(q));
});

watch([query, onlyOpen], () => {
  fileIdx.value = 0;
  toolIdx.value = 0;
});

watch(
  () => ui.recentOpen,
  (open) => {
    if (!open) return;
    query.value = "";
    col.value = "files";
    // 默认高亮第 2 项（上一份打开的文件），仿 IDEA Ctrl+E + Enter 秒切上一个文件！
    fileIdx.value = filteredFiles.value.length > 1 && filteredFiles.value[0]?.active ? 1 : 0;
    toolIdx.value = 0;
    void nextTick(() => inputRef.value?.focus());
  },
  { immediate: true },
);

function switchCol(target: "files" | "tools") {
  // 光标在输入框里有文字时，只有输入框为空才用左右箭头切栏，避免妨碍移动光标
  if (query.value.length > 0) return;
  col.value = target;
}

function move(delta: number) {
  if (col.value === "files") {
    const n = filteredFiles.value.length;
    if (!n) return;
    fileIdx.value = (fileIdx.value + delta + n) % n;
    void nextTick(() =>
      document.getElementById(`rf-f-${fileIdx.value}`)?.scrollIntoView({ block: "nearest" }),
    );
  } else {
    const n = filteredTools.value.length;
    if (!n) return;
    toolIdx.value = (toolIdx.value + delta + n) % n;
    void nextTick(() =>
      document.getElementById(`rf-t-${toolIdx.value}`)?.scrollIntoView({ block: "nearest" }),
    );
  }
}

function onDeleteKey(e: KeyboardEvent) {
  if (query.value.length > 0 || col.value !== "files") return;
  const f = filteredFiles.value[fileIdx.value];
  if (!f) return;
  e.preventDefault();
  removeRecent(f.path);
}

function removeRecent(path: string) {
  editor.removeRecentFile(path);
  if (fileIdx.value >= filteredFiles.value.length) {
    fileIdx.value = Math.max(0, filteredFiles.value.length - 1);
  }
}

async function openFile(path: string) {
  if (editor.activePath && editor.activePath !== path) {
    void import("../../lib/gotoDef").then((m) =>
      m.recordNavLocation(editor.activePath, editor.cursorLine),
    );
  }
  close();
  try {
    await editor.openNote(path);
    ui.view = "editor";
  } catch (e) {
    ui.notify(`打开文件失败：${String(e)}`, "error");
    editor.removeRecentFile(path);
  }
}

function openTool(id: string) {
  close();
  if (id === "project") {
    ui.leftTab = "code";
    ui.leftVisible = true;
  } else if (id === "vcs") {
    ui.leftTab = "vcs";
    ui.leftVisible = true;
  } else if (id === "maven") {
    ui.rightVisible = true;
    ui.setRightTab("maven");
  } else if (id === "ai") {
    ui.rightVisible = true;
    ui.setRightTab("ai");
  } else if (id === "outline") {
    ui.rightVisible = true;
    ui.setRightTab("outline");
  } else if (id === "refs") {
    ui.rightVisible = true;
    ui.setRightTab("refs");
  } else if (id === "terminal") {
    ui.consoleTab = "terminal";
    ui.consoleVisible = true;
  } else if (id === "output") {
    ui.consoleTab = "output";
    ui.consoleVisible = true;
  } else if (id === "bookmarks") {
    ui.bookmarksOpen = true;
  }
}

function chooseSelected() {
  if (col.value === "files") {
    const f = filteredFiles.value[fileIdx.value];
    if (f) void openFile(f.path);
  } else {
    const w = filteredTools.value[toolIdx.value];
    if (w) openTool(w.id);
  }
}

function close() {
  ui.recentOpen = false;
}

function onKey(e: KeyboardEvent) {
  if (ui.recentOpen && e.key === "Escape") {
    e.preventDefault();
    close();
  }
}

onMounted(() => window.addEventListener("keydown", onKey));
onUnmounted(() => window.removeEventListener("keydown", onKey));
</script>

<style scoped>
.rf-modal {
  width: 680px;
  max-width: 92vw;
  margin-top: -10vh;
}
.rf-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 14px 6px;
}
.rf-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-weight: 600;
  color: var(--text-normal);
}
.rf-chk {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  cursor: pointer;
  user-select: none;
}
.rf-search-wrap {
  position: relative;
  display: flex;
  align-items: center;
  margin: 4px 12px 8px;
}
.rf-search-ico {
  position: absolute;
  left: 10px;
  color: var(--text-faint);
  pointer-events: none;
}
.rf-search {
  width: 100%;
  padding-left: 28px;
  padding-right: 26px;
}
.rf-clear {
  position: absolute;
  right: 6px;
  width: 20px;
  height: 20px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-faint);
}
.rf-clear:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.rf-cols {
  display: flex;
  height: 340px;
  max-height: 54vh;
  border-top: 1px solid var(--background-modifier-border);
}
.rf-col {
  display: flex;
  flex-direction: column;
  min-width: 0;
  overflow: hidden;
}
.rf-col-tools {
  width: 210px;
  flex-shrink: 0;
  border-right: 1px solid var(--background-modifier-border);
  background: var(--background-primary-alt);
}
.rf-col-files {
  flex: 1;
}
.rf-col-hd {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 6px 10px;
  font-size: 11px;
  font-weight: 600;
  color: var(--text-faint);
  letter-spacing: 0.02em;
}
.rf-cnt {
  font-weight: 400;
}
.rf-list {
  flex: 1;
  overflow-y: auto;
  padding: 2px 6px 8px;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.rf-row {
  display: flex;
  align-items: center;
  gap: 7px;
  width: 100%;
  padding: 6px 8px;
  border-radius: var(--radius-s);
  color: var(--text-normal);
  font-size: var(--font-ui-size);
  text-align: left;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.rf-row.is-selected {
  background: var(--background-modifier-active-hover);
}
.rf-row:active {
  transform: scale(0.99);
}
.rf-ico {
  color: var(--text-muted);
  flex-shrink: 0;
}
.rf-name {
  white-space: nowrap;
  flex-shrink: 0;
}
.rf-dir {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
}
.rf-hint {
  margin-left: auto;
  color: var(--text-faint);
  font-size: 11px;
  font-family: var(--font-mono);
}
.rf-dirty {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--interactive-accent);
  flex-shrink: 0;
}
.rf-pin {
  color: var(--interactive-accent);
  flex-shrink: 0;
}
.rf-tag {
  padding: 0 5px;
  border-radius: var(--radius-s);
  background: var(--interactive-accent-hover-alt);
  color: var(--interactive-accent);
  font-size: 10px;
  flex-shrink: 0;
}
.rf-rm {
  opacity: 0;
  width: 18px;
  height: 18px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-faint);
  flex-shrink: 0;
}
.rf-row:hover .rf-rm,
.rf-row.is-selected .rf-rm {
  opacity: 0.75;
}
.rf-rm:hover {
  opacity: 1 !important;
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.rf-empty {
  color: var(--text-faint);
  text-align: center;
  padding: 28px 12px;
  font-size: var(--font-ui-smaller);
}
.rf-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 12px;
  border-top: 1px solid var(--background-modifier-border);
  color: var(--text-faint);
  font-size: 11px;
}
@media (hover: none) {
  .rf-row:active {
    transform: none;
  }
}
</style>
