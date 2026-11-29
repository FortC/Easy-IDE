<template>
  <div class="editor-pane">
    <!-- 多标签栏 -->
    <EditorTabs />

    <!-- 头部：后退前进导航 + 仿 IDEA 面包屑路径导航 + 文件名内联重命名 + 格式工具 + 操作 -->
    <div class="ep-header">
      <div v-if="navState.back > 0 || navState.fwd > 0" class="ep-nav-group">
        <button
          class="ep-nav-btn"
          :disabled="navState.back === 0"
          title="返回上一个跳转位置 (Ctrl+Alt+←)"
          aria-label="返回上一个跳转位置"
          @click="goNav('back')"
        >
          <Icon name="chevron-left" :size="13" />
        </button>
        <button
          class="ep-nav-btn"
          :disabled="navState.fwd === 0"
          title="前进到下一个位置 (Ctrl+Alt+→)"
          aria-label="前进到下一个位置"
          @click="goNav('fwd')"
        >
          <Icon name="chevron-right" :size="13" />
        </button>
      </div>
      <div v-if="editor.isOpen" ref="crumbsEl" class="ep-crumbs">
        <template v-for="c in crumbDirs" :key="c.path">
          <button
            class="ep-crumb-dir"
            :title="`${t('ed.locateDir')} (${c.path})`"
            @click="locateBreadcrumbDir(c.path)"
          >
            <span>{{ c.name }}</span>
          </button>
          <Icon name="chevron-right" :size="11" class="ep-crumb-sep" />
        </template>
        <div class="ep-title" :title="editor.activePath" @click="startRename">
          <Icon
            :name="editor.isDirty ? 'pencil' : iconForFile(editor.activePath)"
            :size="13"
            class="ep-title-icon"
          />
          <input
            v-if="renaming"
            ref="renameInput"
            v-model="renameVal"
            class="ep-rename-input"
            @keydown.enter="confirmRename"
            @keydown.esc="cancelRename"
            @blur="confirmRename"
            @click.stop
          />
          <span v-else class="ep-title-text">{{ title }}</span>
          <span v-if="editor.isDirty && !renaming" class="ep-dirty-dot" :title="t('ed.unsaved')" />
          <Icon v-if="!renaming" name="pencil" :size="11" class="ep-rename-hint" :title="t('ed.renameHint')" />
        </div>
      </div>
      <div v-else class="ep-title">
        <Icon name="file-text" :size="13" class="ep-title-icon" />
        <span class="ep-title-text">{{ title }}</span>
      </div>

      <!-- 格式工具：全量内联，窄窗口内部横向滚动（仅 md） -->
      <div v-if="isMdFile && editor.mode !== 'preview'" class="ep-format">
        <template v-for="b in formatBar" :key="b.key">
          <div v-if="b.key.startsWith('d:')" class="ep-f-sep" />
          <button v-else class="ep-f-btn" :title="b.title" @mousedown.prevent @click="runFormat(b.key)">
            {{ b.text }}
          </button>
        </template>
      </div>
      <div v-else class="ep-flex-spacer" />

      <div class="ep-actions">
        <!-- .properties 文件专属：仿 IDEA Native-to-ASCII \uXXXX 中文可读解码开关 -->
        <button
          v-if="isPropsFile"
          class="ep-txt-btn"
          :class="{ 'is-open': editor.decodePropsUnicode }"
          :title="t('ed.decodePropTip')"
          @click="editor.toggleDecodeProps()"
        >
          <Icon name="languages" :size="12" />
          {{ t("ed.decodeProp") }}
        </button>
        <!-- 代码行级提交追溯与当前行提交查看（仿 IDEA Annotate / Blame） -->
        <button
          v-if="editor.isOpen && !isMdFile && vault.vcsKind !== 'none'"
          class="ep-txt-btn"
          :class="{ 'is-open': blameOn }"
          title="开启/关闭每行提交追溯（在行号旁显示每行对应的提交号与作者，点击可看提交详情）"
          @click="toggleBlame"
        >
          <Icon name="clock" :size="12" />
          追溯
        </button>
        <button
          v-if="editor.isOpen && !isMdFile && vault.vcsKind !== 'none'"
          class="ep-txt-btn"
          :title="`查看当前第 ${editor.cursorLine} 行是哪次提交修改的`"
          @click="inspectActiveLine"
        >
          <Icon name="git-branch" :size="12" />
          本行提交
        </button>
        <!-- 一键在左侧项目树中定位当前打开文件 -->
        <button
          v-if="editor.isOpen"
          class="ep-txt-btn"
          :title="t('fe.locate')"
          @click="vault.locatePath(editor.activePath, { openPanel: true, flash: true })"
        >
          <Icon name="crosshair" :size="12" />
        </button>
        <!-- 引用笔记：搜索并插入 [[ ]] 双链（与引用块 > 区分） -->
        <button
          v-if="isMdFile"
          ref="citeBtn"
          class="ep-txt-btn ep-cite-btn"
          :class="{ 'is-open': citeOpen }"
          :title="t('ed.cite')"
          @pointerdown.stop
          @click="citeOpen = !citeOpen"
        >
          <Icon name="link" :size="12" />
          {{ t("ed.citeTxt") }}
        </button>
        <button
          v-if="isMdFile"
          ref="tplBtn"
          class="ep-txt-btn"
          :title="t('ed.tpl')"
          @pointerdown.stop
          @click="tplOpen = !tplOpen"
        >
          <Icon name="copy" :size="12" />
          {{ t("ed.tplTxt") }}
        </button>
        <button
          v-if="isMdFile"
          ref="tagBtn"
          class="ep-txt-btn"
          :title="t('ed.tag')"
          @pointerdown.stop
          @click="tagOpen = !tagOpen"
        >
          <Icon name="tag" :size="12" />
          {{ t("ed.tagTxt") }}
        </button>

        <div v-if="isMdFile" class="ep-seg">
          <button
            v-for="m in modes"
            :key="m.key"
            class="ep-seg-btn"
            :class="{ 'is-active': editor.mode === m.key }"
            :title="m.title"
            @click="editor.setMode(m.key)"
          >
            {{ m.label }}
          </button>
        </div>
        <button
          ref="moreBtn"
          class="ep-txt-btn"
          :class="{ 'is-open': menuOpen }"
          :title="t('ed.moreOps')"
          @pointerdown.stop
          @click="menuOpen = !menuOpen"
        >
          <Icon name="more-horizontal" :size="12" />
          {{ t("ed.moreTxt") }}
        </button>
      </div>

      <!-- 引用笔记下拉：搜索 + 列表，选中插入 [[笔记名]] -->
      <DropdownMenu :open="citeOpen" :anchor="citeBtn" align="right" :title="t('ed.cite')" @close="citeOpen = false">
        <div class="ep-cite-box" @pointerdown.stop>
          <input
            ref="citeInput"
            v-model="citeQuery"
            type="text"
            class="ep-cite-input"
            :placeholder="t('ed.citePh')"
            @keydown.down.prevent="moveCite(1)"
            @keydown.up.prevent="moveCite(-1)"
            @keydown.enter.prevent="insertCiteSelected"
            @keydown.esc="citeOpen = false"
          />
          <div class="ep-cite-list">
            <button
              v-for="(s, i) in citeHits"
              :key="s.path + '|' + s.label"
              class="ep-dd-slot-item ep-cite-item"
              :class="{ 'is-selected': i === citeSelected }"
              @mousemove="citeSelected = i"
              @click="insertCite(s)"
            >
              <Icon name="file-text" :size="14" />
              <span class="ep-cite-label">{{ s.label }}</span>
              <span class="ep-cite-path">{{ s.path }}</span>
            </button>
            <div v-if="citeHits.length === 0" class="ep-dd-tip">{{ t("ed.citeEmpty") }}</div>
          </div>
        </div>
      </DropdownMenu>

      <!-- 套用模板下拉 -->
      <DropdownMenu :open="tplOpen" :anchor="tplBtn" align="right" :title="t('ed.tplTitle')" @close="tplOpen = false">
        <div v-if="templates.length === 0" class="ep-dd-tip">
          {{ tf("ed.tplEmpty", { dir: settings.data.templates_dir || "templates" }) }}
        </div>
        <button
          v-for="tp in templates"
          :key="tp.path"
          class="ep-dd-slot-item"
          @click="applyTemplate(tp.path)"
        >
          <Icon name="file-text" :size="14" />
          <span>{{ tp.name }}</span>
        </button>
      </DropdownMenu>

      <!-- 快速加标签下拉 -->
      <DropdownMenu :open="tagOpen" :anchor="tagBtn" align="right" :title="t('ed.tagTitle')" @close="tagOpen = false">
        <div class="ep-tag-box" @pointerdown.stop>
          <input
            v-model="tagInput"
            type="text"
            class="ep-tag-input"
            :placeholder="t('ed.tagPh')"
            @keydown.enter.prevent="addTag"
            @keydown.esc="tagOpen = false"
          />
          <div v-if="indexStore.tags.length" class="ep-tag-sug">
            <button v-for="tg in tagSuggestions" :key="tg.tag" class="ep-tag-chip" @click="quickAddTag(tg.tag)">
              #{{ tg.tag }}
            </button>
          </div>
        </div>
      </DropdownMenu>

      <!-- 更多操作下拉 -->
      <DropdownMenu
        :open="menuOpen"
        :anchor="moreBtn"
        :items="menuItems"
        align="right"
        @select="onMenuSelect"
        @close="menuOpen = false"
      />
    </div>

    <!-- 主体：代码文件强制纯源码形态 -->
    <div ref="bodyEl" class="ep-body" :class="isMdFile ? `ep-${editor.mode}` : 'ep-source'">
      <div
        v-if="editor.mode !== 'preview' || !isMdFile"
        class="ep-source"
        :style="isMdFile && editor.mode === 'split' ? { width: splitRatio + '%', flex: '0 0 auto' } : {}"
      >
        <SourceEditor v-if="editor.isOpen" />
        <div v-else class="ep-empty">
          <Icon :name="ui.devModule ? 'code' : 'file-text'" :size="40" />
          <p>{{ ui.devModule ? t("ed.emptyHintCode") : t("ed.emptyHint") }}</p>
          <div class="ep-empty-actions">
            <template v-if="ui.devModule">
              <button class="emd-btn emd-btn-accent" @click="ui.openSearch('file')">
                <Icon name="file-text" :size="13" /> {{ t("ed.openFile") }}
              </button>
              <button class="emd-btn" @click="openNewFileDialog">
                <Icon name="file-plus" :size="13" /> {{ t("ed.newFile") }}
              </button>
            </template>
            <button v-else class="emd-btn emd-btn-accent" @click="ui.openNewNote()">
              <Icon name="file-plus" :size="13" /> {{ t("ed.newNote") }}
            </button>
          </div>
        </div>
      </div>
      <div
        v-if="isMdFile && editor.mode === 'split'"
        class="ep-splitter"
        :title="t('ed.splitter')"
        @pointerdown.stop="startSplitDrag"
        @dblclick="splitRatio = 50"
      />
      <div v-if="isMdFile && editor.mode !== 'source'" class="ep-preview">
        <PreviewView v-if="editor.isOpen" @jump="onJump" />
        <div v-else class="ep-empty">
          <Icon name="book" :size="40" />
          <p>{{ t("ed.previewEmpty") }}</p>
        </div>
      </div>
    </div>

    <InputDialog
      v-if="newFileDialog"
      :title="tf('fe.newFileIn', { dir: t('fe.rootDir') })"
      @confirm="confirmNewFile"
      @cancel="newFileDialog = false"
    />
  </div>
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onMounted, onUnmounted, reactive, ref, watch } from "vue";
import Icon from "../common/Icon.vue";
import DropdownMenu, { type DropItem } from "../common/DropdownMenu.vue";
import SourceEditor from "./SourceEditor.vue";
import EditorTabs from "./EditorTabs.vue";
import { useEditorStore } from "../../stores/editor";
import { useUiStore } from "../../stores/ui";
import { useSettingsStore } from "../../stores/settings";
import { useVaultStore } from "../../stores/vault";
import { useNotesIndexStore } from "../../stores/notesIndex";
import { iconForFile, isMarkdown } from "../../lib/filetypes";
import { t, tf } from "../../i18n";

const PreviewView = defineAsyncComponent(() => import("./PreviewView.vue"));
const InputDialog = defineAsyncComponent(() => import("../common/InputDialog.vue"));

const editor = useEditorStore();
const ui = useUiStore();
const settings = useSettingsStore();
const vault = useVaultStore();
const indexStore = useNotesIndexStore();
const menuOpen = ref(false);
const moreBtn = ref<HTMLElement>();
const bodyEl = ref<HTMLElement>();
const crumbsEl = ref<HTMLElement>();
const splitRatio = ref(50);
const blameOn = ref(false);
const navState = reactive({ back: 0, fwd: 0 });

async function goNav(dir: "back" | "fwd") {
  const m = await import("../../lib/gotoDef");
  const cur = editor.activePath ? { path: editor.activePath, line: editor.cursorLine } : null;
  const loc = dir === "back" ? m.popNavBack(cur) : m.popNavForward(cur);
  if (!loc) return;
  if (loc.path === editor.activePath) {
    window.dispatchEvent(new CustomEvent("emd-goto-line", { detail: Math.max(0, loc.line - 1) }));
  } else {
    await editor.openNote(loc.path, { line: Math.max(0, loc.line - 1) });
  }
}

const onNavState = (e: Event) => {
  const d = (e as CustomEvent<{ back: number; fwd: number }>).detail;
  if (d) {
    navState.back = d.back;
    navState.fwd = d.fwd;
  }
};
const onNavGo = (e: Event) => {
  const dir = (e as CustomEvent<"back" | "fwd">).detail;
  if (dir === "back" || dir === "fwd") void goNav(dir);
};
onMounted(() => {
  window.addEventListener("emd-nav-state", onNavState);
  window.addEventListener("emd-nav-go", onNavGo);
});
onUnmounted(() => {
  window.removeEventListener("emd-nav-state", onNavState);
  window.removeEventListener("emd-nav-go", onNavGo);
});

function toggleBlame() {
  blameOn.value = !blameOn.value;
  window.dispatchEvent(new CustomEvent("emd-toggle-blame", { detail: blameOn.value }));
}

function inspectActiveLine() {
  if (!editor.activePath) return;
  void import("../../lib/editorVcs").then((m) =>
    m.inspectLineCommit(editor.activePath, editor.cursorLine),
  );
}

/** 当前活动文档是否 markdown：决定 md 工具栏/预览是否显示 */
const isMdFile = computed(() => isMarkdown(editor.activePath));
/** 当前活动文档是否 .properties（支持 \uXXXX 转义实时中文解码显示） */
const isPropsFile = computed(() => /\.properties$/i.test(editor.activePath));

/** 仿 IDEA 面包屑：拆出父目录层级供点击直达项目树 */
const crumbDirs = computed(() => {
  if (!editor.activePath) return [];
  const parts = editor.activePath.replace(/\\/g, "/").split("/").filter(Boolean);
  if (parts.length <= 1) return [];
  const dirs = parts.slice(0, -1);
  return dirs.map((name, idx) => ({
    name,
    path: dirs.slice(0, idx + 1).join("/"),
  }));
});

function locateBreadcrumbDir(dirPath: string) {
  void vault.locatePath(dirPath, { openPanel: true, flash: true, expandSelf: true });
}

watch(
  () => editor.activePath,
  () => {
    void nextTick(() => {
      if (crumbsEl.value) crumbsEl.value.scrollLeft = crumbsEl.value.scrollWidth;
    });
  },
  { immediate: true },
);

// ---- 模板下拉 ----
const tplOpen = ref(false);
const tplBtn = ref<HTMLElement>();
const templates = ref<{ name: string; path: string }[]>([]);
watch(tplOpen, async (v) => {
  if (v) {
    const { listTemplates } = await import("../../lib/template");
    templates.value = await listTemplates();
  }
});
function applyTemplate(path: string) {
  tplOpen.value = false;
  void import("../../lib/appHelpers").then((m) => m.editorApplyTemplate(path, title.value));
}

// ---- 引用笔记（搜索插入 [[ ]] 双链） ----
const citeOpen = ref(false);
const citeBtn = ref<HTMLElement>();
const citeInput = ref<HTMLInputElement>();
const citeQuery = ref("");
const citeSelected = ref(0);
const citeHits = computed(() => {
  const q = citeQuery.value.trim().toLowerCase();
  const all = indexStore.linkSuggestions;
  const hits = q
    ? all.filter((s) => s.label.toLowerCase().includes(q) || s.path.toLowerCase().includes(q))
    : all;
  return hits.slice(0, 50);
});
watch(citeOpen, (v) => {
  if (v) {
    citeQuery.value = "";
    citeSelected.value = 0;
    nextTick(() => citeInput.value?.focus());
  }
});
function moveCite(d: number) {
  const n = citeHits.value.length;
  if (n === 0) return;
  citeSelected.value = (citeSelected.value + d + n) % n;
}
function insertCiteSelected() {
  const hit = citeHits.value[citeSelected.value];
  if (hit) insertCite(hit);
}
function insertCite(hit: { label: string }) {
  citeOpen.value = false;
  if (!editor.isOpen) return;
  window.dispatchEvent(new CustomEvent("emd-insert-text", { detail: `[[${hit.label}]]` }));
}

// ---- 快速加标签 ----
const tagOpen = ref(false);
const tagBtn = ref<HTMLElement>();
const tagInput = ref("");
const tagSuggestions = computed(() => indexStore.tags.slice(0, 12));
watch(tagOpen, (v) => {
  if (v) nextTick(() => {
    tagInput.value = "";
  });
});
function addTag() {
  const tg = tagInput.value.trim().replace(/^#/, "");
  if (!tg) return;
  quickAddTag(tg);
}
async function quickAddTag(tag: string) {
  if (!editor.isOpen) return;
  const { addTagToContent } = await import("../../lib/tags");
  editor.setContent(await addTagToContent(editor.content, tag));
  tagOpen.value = false;
}

// ---- 标题重命名 ----
const renaming = ref(false);
const renameVal = ref("");
const renameInput = ref<HTMLInputElement>();
function startRename() {
  if (!editor.isOpen || renaming.value) return;
  renameVal.value = title.value;
  renaming.value = true;
  nextTick(() => {
    renameInput.value?.focus();
    renameInput.value?.select();
  });
}
function cancelRename() {
  renaming.value = false;
}
function confirmRename() {
  if (!renaming.value) return;
  const name = renameVal.value.trim();
  renaming.value = false;
  if (!name || name === title.value) return;
  void import("../../lib/appHelpers").then((m) => m.editorRenameCurrent(name));
}

const title = computed(() => {
  if (!editor.activePath) return t("ed.notOpen");
  const name = editor.activePath.split("/").pop() || "";
  return isMdFile.value ? name.replace(/\.md$/i, "") : name;
});

// ---- 空状态「新建文件」（代码语境） ----
const newFileDialog = ref(false);
function openNewFileDialog() {
  newFileDialog.value = true;
}
function confirmNewFile(name: string) {
  newFileDialog.value = false;
  void import("../../lib/appHelpers").then((m) => m.editorCreateFileAtRoot(name));
}

const modes = computed(() => [
  { key: "source" as const, label: t("ed.src"), title: t("ed.mSource") },
  { key: "split" as const, label: t("ed.split"), title: t("ed.mSplit") },
  { key: "preview" as const, label: t("ed.read"), title: t("ed.mPreview") },
]);

// ---------- 格式工具栏（全量内联，窄窗口横向滚动） ----------
const formatBar = computed(() => [
  { key: "h1", text: "H1", title: t("ed.fH1") },
  { key: "h2", text: "H2", title: t("ed.fH2") },
  { key: "h3", text: "H3", title: t("ed.fH3") },
  { key: "d:1", text: "", title: "" },
  { key: "bold", text: t("ed.fBold"), title: "Ctrl+B" },
  { key: "italic", text: t("ed.fItalic"), title: "Ctrl+I" },
  { key: "mark", text: t("ed.fMark"), title: "==" },
  { key: "icode", text: t("ed.fCode"), title: "`" },
  { key: "strike", text: t("ed.fStrike"), title: "~~" },
  { key: "d:2", text: "", title: "" },
  { key: "link", text: t("ed.fLink"), title: "" },
  { key: "wikilink", text: t("ed.fWiki"), title: "[[ ]]" },
  { key: "image", text: t("ed.fImage"), title: "" },
  { key: "d:3", text: "", title: "" },
  { key: "ul", text: t("ed.fList"), title: "" },
  { key: "ol", text: t("ed.fOl"), title: "" },
  { key: "task", text: t("ed.fTask"), title: "" },
  { key: "taskdone", text: t("ed.fTaskDone"), title: "" },
  { key: "quote", text: t("ed.fQuote"), title: "" },
  { key: "d:4", text: "", title: "" },
  { key: "indent", text: t("ed.fIndent"), title: "" },
  { key: "outdent", text: t("ed.fOutdent"), title: "" },
  { key: "table", text: t("ed.fTable"), title: "" },
  { key: "hr", text: t("ed.fHr"), title: "" },
  { key: "clearfmt", text: t("ed.fClear"), title: "" },
]);

function runFormat(key: string) {
  window.dispatchEvent(new CustomEvent("emd-format", { detail: key }));
}

const menuItems = ref<DropItem[]>([]);
watch(menuOpen, (v) => {
  if (!v) return;
  void import("../../lib/appHelpers").then((m) => {
    menuItems.value = m.buildEditorMenuItems(editor.isOpen, isMdFile.value);
  });
});

function onMenuSelect(key: string) {
  menuOpen.value = false;
  void import("../../lib/appHelpers").then((m) => m.execEditorMenuAction(key));
}

/** 分屏分隔条拖拽 */
function startSplitDrag(e: PointerEvent) {
  e.preventDefault();
  const body = bodyEl.value;
  if (!body) return;
  const rect = body.getBoundingClientRect();
  const onMove = (ev: PointerEvent) => {
    const pct = ((ev.clientX - rect.left) / rect.width) * 100;
    splitRatio.value = Math.min(80, Math.max(20, pct));
  };
  const onUp = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    document.body.classList.remove("is-resizing", "is-col-resizing");
  };
  document.body.classList.add("is-resizing", "is-col-resizing");
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

async function onJump(target: { path?: string; anchor?: string; line?: number }) {
  if (!target.path) return;
  await editor.openNote(target.path, {
    anchor: target.anchor,
    line: target.line,
  });
}
</script>

<style scoped>
.editor-pane {
  height: 100%;
  width: 100%;
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  background: var(--background-primary);
  overflow: hidden;
}

/* ---------- 头部（单行） ---------- */
.ep-header {
  height: 36px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 8px 0 14px;
  background: var(--background-secondary);
  border-bottom: 1px solid var(--background-modifier-border);
  overflow: hidden;
  flex-wrap: nowrap;
}
.ep-nav-group {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  flex-shrink: 0;
  padding-right: 4px;
  border-right: 1px solid var(--background-modifier-border);
}
.ep-nav-btn {
  width: 22px;
  height: 22px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.ep-nav-btn:hover:not(:disabled) {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ep-nav-btn:active:not(:disabled) {
  transform: scale(0.94);
}
.ep-nav-btn:disabled {
  opacity: 0.32;
  cursor: default;
}
.ep-crumbs {
  display: flex;
  align-items: center;
  gap: 2px;
  flex: 0 1 auto;
  min-width: 0;
  overflow-x: auto;
  overflow-y: hidden;
  scrollbar-width: none;
  white-space: nowrap;
}
.ep-crumbs::-webkit-scrollbar {
  display: none;
}
.ep-crumb-dir {
  display: inline-flex;
  align-items: center;
  height: 22px;
  padding: 0 5px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  flex-shrink: 0;
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.ep-crumb-dir:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ep-crumb-dir:active {
  transform: scale(0.96);
}
@media (hover: none) {
  .ep-crumb-dir:active,
  .ep-nav-btn:active {
    transform: none;
  }
}
.ep-crumb-sep {
  color: var(--text-faint);
  flex-shrink: 0;
  opacity: 0.7;
}
.ep-title {
  display: flex;
  align-items: center;
  gap: 6px;
  flex: 0 0 auto;
  min-width: 0;
  color: var(--text-muted);
  cursor: text;
  border-radius: var(--radius-s);
  padding: 3px 5px;
  transition: background var(--anim-fast);
  white-space: nowrap;
}
.ep-title:hover {
  background: var(--background-modifier-hover);
}
.ep-rename-hint {
  opacity: 0;
  color: var(--text-faint);
  flex-shrink: 0;
}
.ep-title:hover .ep-rename-hint {
  opacity: 0.9;
}
.ep-rename-input {
  width: 120px;
  max-width: 100%;
  height: 22px;
  background: var(--background-primary);
  border: 1px solid var(--interactive-accent);
  border-radius: var(--radius-s);
  padding: 0 6px;
  color: var(--text-normal);
  font-weight: 600;
}
.ep-title-icon {
  color: var(--text-faint);
  flex-shrink: 0;
}
.ep-title-text {
  font-weight: 600;
  color: var(--text-normal);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ep-dirty-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--interactive-accent);
  flex-shrink: 0;
}
.ep-flex-spacer {
  flex: 1 1 auto;
  min-width: 10px;
}

/* 格式按钮组：弹性中段，占满可用空间；窄窗口内部横向滚动 */
.ep-format {
  flex: 1 1 0;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 2px;
  flex-wrap: nowrap;
  padding: 0 4px 0 2px;
  border-left: 1px solid var(--background-modifier-border);
  margin-left: 6px;
  overflow-x: auto;
  overflow-y: hidden;
  scrollbar-width: none;
}
.ep-format::-webkit-scrollbar {
  display: none;
}
.ep-f-btn {
  height: 24px;
  padding: 0 7px;
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  font-size: 12px;
  white-space: nowrap;
  transition: background var(--anim-fast), color var(--anim-fast);
}
.ep-f-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ep-f-sep {
  width: 1px;
  height: 14px;
  margin: 0 4px;
  background: var(--background-modifier-border);
  flex-shrink: 0;
}

/* 右侧操作按钮：图标+文字 */
.ep-actions {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
  padding-left: 4px;
}
.ep-txt-btn {
  height: 26px;
  padding: 0 8px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  font-size: 12px;
  white-space: nowrap;
  transition: background var(--anim-fast), color var(--anim-fast);
}
.ep-txt-btn:hover,
.ep-txt-btn.is-open {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ep-seg {
  display: flex;
  gap: 2px;
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  padding: 2px;
}
.ep-seg-btn {
  height: 22px;
  padding: 0 9px;
  display: inline-flex;
  align-items: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  font-size: 12px;
  white-space: nowrap;
  transition: background var(--anim-fast), color var(--anim-fast);
}
.ep-seg-btn:hover {
  color: var(--text-normal);
}
.ep-seg-btn.is-active {
  background: var(--background-modifier-active-hover);
  color: var(--text-normal);
}

/* 下拉内嵌内容 */
.ep-dd-tip {
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  padding: 8px 10px;
  max-width: 240px;
  line-height: 1.5;
}
.ep-dd-slot-item {
  display: flex;
  align-items: center;
  gap: 9px;
  width: 100%;
  padding: 6px 10px;
  border-radius: var(--radius-s);
  color: var(--text-normal);
  font-size: var(--font-ui-size);
  text-align: left;
}
.ep-dd-slot-item:hover {
  background: var(--background-modifier-hover);
}
.ep-tag-box {
  padding: 6px;
  width: 240px;
}
.ep-tag-input {
  width: 100%;
}
.ep-tag-sug {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  margin-top: 8px;
}
.ep-tag-chip {
  background: var(--tag-background);
  color: var(--tag-color);
  border-radius: var(--radius-m);
  padding: 2px 8px;
  font-size: var(--font-ui-smaller);
}
.ep-tag-chip:hover {
  background: var(--tag-background-hover);
}

/* 引用笔记下拉 */
.ep-cite-box {
  padding: 6px;
  width: 300px;
}
.ep-cite-input {
  width: 100%;
}
.ep-cite-list {
  margin-top: 4px;
  max-height: 280px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.ep-cite-item.is-selected {
  background: var(--background-modifier-hover);
}
.ep-cite-label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  text-align: left;
}
.ep-cite-path {
  flex-shrink: 0;
  max-width: 96px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
}
.ep-cite-btn {
  color: var(--text-normal);
}
.ep-cite-btn:hover {
  color: var(--text-normal);
}

/* ---------- 主体 ---------- */
.ep-body {
  flex: 1 1 0;
  width: 100%;
  min-height: 0;
  display: flex;
}
.ep-source,
.ep-preview {
  flex: 1 1 0;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}
.ep-splitter {
  width: 7px;
  margin: 0 -3px;
  flex: 0 0 auto;
  cursor: col-resize;
  position: relative;
  z-index: 5;
}
.ep-splitter::after {
  content: "";
  position: absolute;
  left: 3px;
  top: 0;
  bottom: 0;
  width: 1px;
  background: var(--background-modifier-border);
  /* 只过渡 background：改 width 会触发 reflow（红线2）。加粗用 inset box-shadow 表达。 */
  transition: background var(--anim-hover), box-shadow var(--anim-hover);
}
.ep-splitter:hover::after {
  background: var(--interactive-accent);
  box-shadow: 0 0 0 1px var(--interactive-accent);
}
.ep-empty {
  height: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 14px;
  color: var(--text-faint);
}
.ep-empty-actions {
  display: flex;
  gap: 8px;
}
</style>
