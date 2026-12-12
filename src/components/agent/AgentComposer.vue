<template>
  <div
    class="ag-input-area"
    :class="{ 'is-drag': dragOver }"
    @dragover.prevent="dragOver = true"
    @dragleave.self="dragOver = false"
    @drop.prevent="onDrop"
  >
    <!-- 快捷动作 chips（随语境切换） -->
    <div class="ag-chips">
      <button
        v-for="a in actions"
        :key="a.key"
        class="ag-chip"
        :class="{ 'is-recipe': recipeBadge(a.key) }"
        :title="t(a.title)"
        :disabled="agent.streaming"
        @click="runAction(a.key)"
      >
        <Icon :name="a.icon" :size="12" />
        <span>{{ t(a.label) }}</span>
      </button>
    </div>

    <!-- 悬浮 `/` 技能与命令面板 或 `@` 文件/笔记引用面板 -->
    <div v-if="popupMode" class="ag-pop" role="listbox">
      <div class="ag-pop-head">
        <template v-if="popupMode === 'slash'">
          <span>斜杠命令与已探测技能（项目 / 本机）</span>
          <span class="ag-pop-hint">↑↓ · Enter · Esc</span>
        </template>
        <template v-else>
          <div class="ag-drawer-tabs">
            <button
              v-for="tab in FILE_TABS"
              :key="tab.id"
              class="ag-src-tab"
              :class="{ 'is-on': fileTab === tab.id }"
              @mousedown.prevent="setFileTab(tab.id)"
            >
              {{ tab.label }}
            </button>
          </div>
          <span class="ag-pop-hint">点击或 Enter 加入</span>
          <button class="ag-mini-ic" title="关闭" @mousedown.prevent="closePopup">
            <Icon name="x" :size="11" />
          </button>
        </template>
      </div>
      <div v-if="popupMode === 'file' && pickerManual" class="ag-pop-search-wrap">
        <input
          ref="fileSearchEl"
          v-model="popupQuery"
          type="text"
          class="ag-drawer-search"
          :placeholder="fileTab === 'note' ? '筛选笔记标题或路径 (.md)…' : '筛选工作区代码或笔记文件…'"
          @input="void refreshFileHits(popupQuery)"
          @keydown="onPickerKeydown"
        />
      </div>
      <div class="ag-pop-list">
        <template v-if="popupMode === 'slash'">
          <button
            v-for="(item, idx) in slashItems"
            :key="item.key"
            class="ag-pop-row"
            :class="{ 'is-sel': idx === popupIdx }"
            @mousedown.prevent="applySlashItem(item)"
            @mouseenter="popupIdx = idx"
          >
            <Icon :name="item.icon" :size="12" class="ag-pop-ic" />
            <span class="ag-pop-cmd">/{{ item.cmd }}</span>
            <span class="ag-pop-tag" :class="item.tagClass">{{ item.tag }}</span>
            <span class="ag-pop-desc">{{ item.desc }}</span>
          </button>
          <div v-if="slashItems.length === 0" class="ag-pop-empty">
            未匹配到技能或命令，可点底部「技能」刷新扫描本机目录
          </div>
        </template>
        <template v-else>
          <button
            v-for="(f, idx) in fileItems"
            :key="f.path"
            class="ag-pop-row"
            :class="{ 'is-sel': idx === popupIdx, 'is-picked': isFileAttached(f.path) }"
            @mousedown.prevent="applyFileItem(f, $event)"
            @mouseenter="popupIdx = idx"
          >
            <Icon :name="f.kind === 'note' ? 'book' : 'file-code'" :size="12" class="ag-pop-ic" />
            <span class="ag-pop-cmd">{{ f.name }}</span>
            <span v-if="f.cur" class="ag-pop-tag is-proj">当前</span>
            <span v-else-if="f.kind === 'note'" class="ag-pop-tag">笔记</span>
            <span class="ag-pop-desc ag-mono">{{ f.path }}</span>
            <Icon v-if="isFileAttached(f.path)" name="check" :size="11" class="ag-skill-ok" />
          </button>
          <div v-if="fileItems.length === 0" class="ag-pop-empty">
            {{ fileTab === "note" ? "当前工作区未匹配到 .md 笔记" : "未找到匹配的工作区文件或笔记" }}
          </div>
        </template>
      </div>
    </div>

    <!-- 技能库浏览抽屉（支持按来源筛选：全部 / 项目 / Claude / Codex / WorkBuddy 等） -->
    <div v-if="skillDrawerOpen" class="ag-drawer">
      <div class="ag-drawer-head">
        <span class="ag-drawer-title">技能库（{{ skills.length }}）</span>
        <div class="ag-drawer-tabs">
          <button
            v-for="src in skillSources"
            :key="src"
            class="ag-src-tab"
            :class="{ 'is-on': skillFilter === src }"
            @click="skillFilter = src"
          >
            {{ src }}
          </button>
        </div>
        <button class="ag-mini-ic" title="重新扫描项目与本机 Skill 目录" @click="loadSkillList(true)">
          <Icon name="refresh-cw" :size="11" />
        </button>
        <button class="ag-mini-ic" title="关闭" @click="skillDrawerOpen = false">
          <Icon name="x" :size="11" />
        </button>
      </div>
      <input
        v-model="skillSearch"
        type="text"
        class="ag-drawer-search"
        placeholder="筛选技能名称或描述…"
      />
      <div class="ag-drawer-list">
        <button
          v-for="s in filteredDrawerSkills"
          :key="s.path"
          class="ag-skill-row"
          :class="{ 'is-picked': isSkillAttached(s.id) }"
          :title="s.path"
          @click="toggleSkillAttach(s)"
        >
          <div class="ag-skill-top">
            <span class="ag-pop-cmd">/{{ s.id }}</span>
            <span class="ag-pop-tag" :class="s.scope === 'project' ? 'is-proj' : ''">{{ s.source }}</span>
            <Icon v-if="isSkillAttached(s.id)" name="check" :size="11" class="ag-skill-ok" />
          </div>
          <div v-if="s.description" class="ag-skill-desc">{{ s.description }}</div>
        </button>
        <div v-if="filteredDrawerSkills.length === 0" class="ag-pop-empty">
          未扫描到技能（支持项目 .claude/.codex/.easyide/skills 与本机 ~/.claude、~/.codex、~/.workbuddy、~/.cursor 等）
        </div>
      </div>
    </div>

    <!-- 紧凑整合的对话输入卡（附件预览 + 文本输入 + 底部操作栏） -->
    <div class="ag-composer-box">
      <!-- 已挂载上下文与附件条：代码选区 / Skill 胶囊 / 文件与笔记胶囊 / 图片缩略图 -->
      <div v-if="hasAttachments" class="ag-att-bar">
        <span v-if="agent.contextSelection" class="ag-att-pill is-sel">
          <Icon name="file-code" :size="11" />
          <span class="ag-att-txt">
            {{ agent.contextSelection.name }} L{{ agent.contextSelection.from + 1 }}-{{ agent.contextSelection.to + 1 }}
          </span>
          <button class="ag-att-x" :title="t('ag.ctxRemove')" @click="agent.clearSelectionContext()">
            <Icon name="x" :size="10" />
          </button>
        </span>
        <span
          v-for="s in attachedSkills"
          :key="s.id"
          class="ag-att-pill is-skill"
          :title="`${s.source} · ${s.path}`"
        >
          <Icon name="zap" :size="11" />
          <span class="ag-att-txt">/{{ s.id }}</span>
          <button class="ag-att-x" title="移除技能" @click="removeSkill(s.id)">
            <Icon name="x" :size="10" />
          </button>
        </span>
        <span
          v-for="f in attachedFiles"
          :key="f.path"
          class="ag-att-pill is-file"
          :class="{ 'is-note': f.kind === 'note' || f.path.toLowerCase().endsWith('.md') }"
          :title="f.path"
        >
          <Icon
            :name="f.isDir ? 'folder' : f.kind === 'note' || f.path.toLowerCase().endsWith('.md') ? 'book' : 'file-code'"
            :size="11"
          />
          <span class="ag-att-txt">@{{ f.isDir ? `${f.name}/` : f.name }}</span>
          <button class="ag-att-x" title="移除" @click="removeFile(f.path)">
            <Icon name="x" :size="10" />
          </button>
        </span>
        <div
          v-for="(img, idx) in attachedImages"
          :key="idx"
          class="ag-img-thumb"
          :title="img.name"
        >
          <img :src="`data:${img.mime};base64,${img.data}`" :alt="img.name" />
          <button class="ag-img-x" title="移除图片" @click="removeImage(idx)">
            <Icon name="x" :size="9" />
          </button>
        </div>
      </div>

      <!-- 主输入框（支持 `/` 技能、`/` 命令、`@` 文件与笔记、Ctrl+V 粘贴截图、拖拽左侧树或外部文件） -->
      <textarea
        ref="inputEl"
        v-model="draft"
        class="ag-input"
        placeholder="描述任务，/ 技能，@ 引用代码或笔记，可拖拽左侧树节点或粘贴截图（Ctrl+Enter 发送）"
        :disabled="agent.streaming"
        rows="3"
        @input="onInputChange"
        @keydown="onKeydown"
        @paste="onPaste"
      />

      <!-- 底部 Harness 工具栏 -->
      <div class="ag-input-actions">
        <div class="ag-bar-left">
          <button
            type="button"
            class="ag-bar-btn"
            :class="{ 'is-on': skillDrawerOpen }"
            :disabled="agent.streaming"
            title="浏览并引用本机/项目 Skill（也可直接输入 / 唤起）"
            @click="toggleSkillDrawer"
          >
            <Icon name="zap" :size="12" />
            <span>技能</span>
            <span v-if="skills.length" class="ag-bar-cnt">{{ skills.length }}</span>
          </button>
          <button
            type="button"
            class="ag-bar-btn"
            :class="{ 'is-on': popupMode === 'file' && fileTab !== 'note' }"
            :disabled="agent.streaming"
            title="选择工作区代码文件或目录加入上下文（也可直接输入 @ 检索，或从左侧树右键/拖拽加入）"
            @click="openFilePicker('all')"
          >
            <Icon name="file-plus" :size="12" />
            <span>文件</span>
          </button>
          <button
            type="button"
            class="ag-bar-btn"
            :class="{ 'is-on': popupMode === 'file' && fileTab === 'note' }"
            :disabled="agent.streaming"
            title="从项目笔记 (.md) 清单直接选择加入对话上下文"
            @click="openFilePicker('note')"
          >
            <Icon name="book" :size="12" />
            <span>笔记</span>
            <span v-if="notesIndex.notes.length" class="ag-bar-cnt">{{ notesIndex.notes.length }}</span>
          </button>
          <button
            v-if="canQuickAttachActive"
            type="button"
            class="ag-bar-btn"
            :disabled="agent.streaming"
            :title="`一键附加当前打开文件：${editor.activePath}`"
            @click="attachActiveEditorFile"
          >
            <Icon name="plus" :size="11" />
            <span>当前文件</span>
          </button>
          <button
            type="button"
            class="ag-bar-btn"
            :disabled="agent.streaming"
            title="附加图片用于多模态识图（支持 Ctrl+V 粘贴截图或拖拽）"
            @click="imageInputEl?.click()"
          >
            <Icon name="image" :size="12" />
            <span>图片</span>
          </button>
          <button
            v-if="agent.items.length >= 2"
            type="button"
            class="ag-bar-btn"
            :class="{ 'is-warn': agent.contextChars > 45000 }"
            :disabled="agent.streaming"
            :title="`当前上下文约 ${ctxLabel}，点击执行 /compact 压缩总结以支持更长轮次`"
            @click="agent.compact()"
          >
            <Icon name="minimize-2" :size="11" />
            <span>{{ ctxLabel }}</span>
          </button>
        </div>

        <input
          ref="imageInputEl"
          type="file"
          accept="image/png,image/jpeg,image/webp,image/gif"
          multiple
          class="ag-hidden"
          @change="onImagePicked"
        />

        <button v-if="agent.streaming" class="emd-btn emd-btn-sm" @click="confirmStopAgent">
          <Icon name="square" :size="11" /> {{ t("ag.stop") }}
        </button>
        <button
          v-else
          class="emd-btn emd-btn-sm emd-btn-accent"
          :disabled="!canSend"
          @click="send"
        >
          <Icon name="play" :size="11" /> {{ t("ag.send") }}
        </button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import Icon from "../common/Icon.vue";
import { useAgentStore } from "../../stores/agent";
import { useUiStore } from "../../stores/ui";
import { useEditorStore } from "../../stores/editor";
import { useConsoleStore } from "../../stores/console";
import { useRecipeStore } from "../../stores/recipe";
import { useVaultStore } from "../../stores/vault";
import { useNotesIndexStore } from "../../stores/notesIndex";
import {
  actionsOf,
  RECIPE_ACTIONS,
  type DevAction,
  type NoteAction,
} from "../../stores/actions";
import { api } from "../../ipc/tauri";
import type { AgentFileAttachment, AgentImage, SkillMeta } from "../../types";
import { t } from "../../i18n";

const emit = defineEmits<{ (e: "open-engine"): void }>();

const agent = useAgentStore();
const ui = useUiStore();
const editor = useEditorStore();
const consoleStore = useConsoleStore();
const recipeStore = useRecipeStore();
const vault = useVaultStore();
const notesIndex = useNotesIndexStore();

const inputEl = ref<HTMLTextAreaElement>();
const fileSearchEl = ref<HTMLInputElement>();
const imageInputEl = ref<HTMLInputElement>();
const draft = ref("");
const dragOver = ref(false);

const skills = ref<SkillMeta[]>([]);
const attachedSkills = ref<SkillMeta[]>([]);
const attachedFiles = ref<AgentFileAttachment[]>([]);
const attachedImages = ref<AgentImage[]>([]);

const skillDrawerOpen = ref(false);
const skillFilter = ref("全部");

async function confirmStopAgent() {
  if (!agent.streaming) return;
  const ok = await ui.confirm("确定停止当前 AI 生成？已输出的内容会保留。", {
    title: "确认停止 AI 生成",
    danger: true,
    confirmText: "停止",
  });
  if (!ok) return;
  agent.stop();
  ui.notify("已停止 AI 生成", "info");
}
const skillSearch = ref("");

// `/` 与 `@` 悬浮补全状态
const popupMode = ref<"" | "slash" | "file">("");
const pickerManual = ref(false);
const fileTab = ref<"all" | "code" | "note">("all");
const FILE_TABS: { id: "all" | "code" | "note"; label: string }[] = [
  { id: "all", label: "全部" },
  { id: "code", label: "代码文件" },
  { id: "note", label: "笔记 (.md)" },
];
const popupQuery = ref("");
const popupStart = ref(0);
const popupIdx = ref(0);
const fileHits = ref<{ name: string; path: string; cur?: boolean; kind: "code" | "note" }[]>([]);
let fileSearchSeq = 0;

const canQuickAttachActive = computed(
  () => !!editor.activePath && !attachedFiles.value.some((f) => f.path === editor.activePath),
);

const actions = computed(() => actionsOf(ui.context));

const hasAttachments = computed(
  () =>
    !!agent.contextSelection ||
    attachedSkills.value.length > 0 ||
    attachedFiles.value.length > 0 ||
    attachedImages.value.length > 0,
);

const canSend = computed(
  () =>
    !!draft.value.trim() ||
    attachedSkills.value.length > 0 ||
    attachedFiles.value.length > 0 ||
    attachedImages.value.length > 0,
);

const ctxLabel = computed(() => {
  const n = agent.contextChars;
  if (n < 1000) return `${n}字`;
  return `${(n / 1000).toFixed(1)}k`;
});

interface SlashItem {
  key: string;
  cmd: string;
  tag: string;
  tagClass: string;
  desc: string;
  icon: string;
  builtin?: "compact" | "new" | "skills" | "file" | "image" | "model" | "review" | "errors" | "explain";
  skill?: SkillMeta;
}

const BUILTIN_CMDS: SlashItem[] = [
  { key: "b:review", cmd: "review", tag: "AI", tagClass: "is-proj", desc: "拉取当前 Git/SVN 未提交变更，让 AI 深度审查", icon: "git-branch", builtin: "review" },
  { key: "b:errors", cmd: "errors", tag: "AI", tagClass: "is-proj", desc: "汇总当前控制台报错与问题，让 AI 定位修复", icon: "alert-triangle", builtin: "errors" },
  { key: "b:explain", cmd: "explain", tag: "AI", tagClass: "is-proj", desc: "解读当前打开文件或选中代码的核心逻辑", icon: "book", builtin: "explain" },
  { key: "b:compact", cmd: "compact", tag: "内置", tagClass: "is-sys", desc: "压缩当前长对话上下文，释放空间继续长轮次", icon: "minimize-2", builtin: "compact" },
  { key: "b:skills", cmd: "skills", tag: "内置", tagClass: "is-sys", desc: "浏览并按来源筛选项目与本机全部 Skill", icon: "zap", builtin: "skills" },
  { key: "b:file", cmd: "file", tag: "内置", tagClass: "is-sys", desc: "附加工作区代码或文档文件到上下文", icon: "file-plus", builtin: "file" },
  { key: "b:image", cmd: "image", tag: "内置", tagClass: "is-sys", desc: "选择图片用于多模态识图对话", icon: "image", builtin: "image" },
  { key: "b:model", cmd: "model", tag: "内置", tagClass: "is-sys", desc: "快速切换 AI 接口模型或本机 CLI", icon: "terminal", builtin: "model" },
  { key: "b:new", cmd: "new", tag: "内置", tagClass: "is-sys", desc: "清空并开启新会话", icon: "plus", builtin: "new" },
];

const slashItems = computed<SlashItem[]>(() => {
  const q = popupQuery.value.trim().toLowerCase();
  const builtins = q
    ? BUILTIN_CMDS.filter((b) => b.cmd.includes(q) || b.desc.toLowerCase().includes(q))
    : BUILTIN_CMDS;
  const matchedSkills: SlashItem[] = skills.value
    .filter(
      (s) =>
        !q ||
        s.id.toLowerCase().includes(q) ||
        s.name.toLowerCase().includes(q) ||
        s.description.toLowerCase().includes(q) ||
        s.source.toLowerCase().includes(q),
    )
    .slice(0, 24)
    .map((s) => ({
      key: `s:${s.path}`,
      cmd: s.id,
      tag: s.source,
      tagClass: s.scope === "project" ? "is-proj" : "",
      desc: s.description || s.path,
      icon: "zap",
      skill: s,
    }));
  return [...builtins, ...matchedSkills];
});

const fileItems = computed(() => fileHits.value);

const skillSources = computed(() => {
  const set = new Set<string>(["全部"]);
  for (const s of skills.value) set.add(s.source);
  return [...set];
});

const filteredDrawerSkills = computed(() => {
  const q = skillSearch.value.trim().toLowerCase();
  return skills.value.filter((s) => {
    if (skillFilter.value !== "全部" && s.source !== skillFilter.value) return false;
    if (!q) return true;
    return (
      s.id.toLowerCase().includes(q) ||
      s.name.toLowerCase().includes(q) ||
      s.description.toLowerCase().includes(q)
    );
  });
});

function recipeBadge(key: string): "active" | "stale" | null {
  if (!RECIPE_ACTIONS.includes(key as DevAction)) return null;
  const st = recipeStore.statusOf(key as DevAction);
  if (!st) return null;
  return st.valid ? "active" : "stale";
}

async function runAction(key: string) {
  if (agent.streaming) return;
  const { devPrompt, notePrompt, staleNoteOf } = await import("../../lib/actionPrompts");
  if (ui.context === "note") {
    const sel = agent.contextSelection?.text ?? "";
    const prompt = notePrompt(key as NoteAction, {
      title: editor.activePath.split("/").pop() ?? "",
      content: editor.content,
      selection: sel,
    });
    agent.clearSelectionContext();
    await agent.run(prompt);
    return;
  }
  const k = key as DevAction;
  if (RECIPE_ACTIONS.includes(k)) {
    const handled = await recipeStore.runFast(k);
    if (handled) return;
  }
  const prompt = devPrompt(k, {
    file: editor.activePath,
    consoleTail: consoleStore.tail,
    staleNote: staleNoteOf(k, (kk) => recipeStore.statusOf(kk)),
  });
  agent.openPanel();
  await agent.run(prompt);
  if (RECIPE_ACTIONS.includes(k) && agent.lastCommandLog.length > 0) {
    recipeStore.propose(k, agent.lastCommandLog, { conversationId: agent.sessionId, prompt });
  }
}

async function loadSkillList(force = false) {
  const runner = await import("../../lib/agentRunner");
  skills.value = await runner.listSkills(force);
}

function isSkillAttached(id: string): boolean {
  return attachedSkills.value.some((s) => s.id === id);
}

function toggleSkillAttach(s: SkillMeta) {
  if (isSkillAttached(s.id)) {
    removeSkill(s.id);
  } else {
    attachedSkills.value = [...attachedSkills.value, s];
  }
}

function removeSkill(id: string) {
  attachedSkills.value = attachedSkills.value.filter((s) => s.id !== id);
}

function attachFile(f: AgentFileAttachment) {
  if (attachedFiles.value.some((x) => x.path === f.path)) return;
  const kind = f.kind ?? (f.isDir ? "dir" : f.path.toLowerCase().endsWith(".md") ? "note" : "code");
  attachedFiles.value = [...attachedFiles.value, { ...f, kind }];
}

function isFileAttached(path: string): boolean {
  return attachedFiles.value.some((x) => x.path === path);
}

function attachActiveEditorFile() {
  if (!editor.activePath) return;
  const name = editor.activePath.split("/").pop() || editor.activePath;
  attachFile({ name, path: editor.activePath });
  inputEl.value?.focus();
}

function removeFile(path: string) {
  attachedFiles.value = attachedFiles.value.filter((f) => f.path !== path);
}

function removeImage(idx: number) {
  attachedImages.value = attachedImages.value.filter((_, i) => i !== idx);
}

function toggleSkillDrawer() {
  skillDrawerOpen.value = !skillDrawerOpen.value;
  if (skillDrawerOpen.value) {
    popupMode.value = "";
    pickerManual.value = false;
    if (!skills.value.length) void loadSkillList(true);
  }
}

function openFilePicker(tab: "all" | "code" | "note") {
  skillDrawerOpen.value = false;
  if (popupMode.value === "file" && pickerManual.value && fileTab.value === tab) {
    closePopup();
    return;
  }
  fileTab.value = tab;
  pickerManual.value = true;
  popupMode.value = "file";
  popupQuery.value = "";
  popupIdx.value = 0;
  void refreshFileHits("");
  void nextTick(() => fileSearchEl.value?.focus());
}

function setFileTab(tab: "all" | "code" | "note") {
  fileTab.value = tab;
  popupIdx.value = 0;
  void refreshFileHits(popupQuery.value);
}

function triggerFilePicker() {
  openFilePicker("all");
}

function closePopup() {
  popupMode.value = "";
  pickerManual.value = false;
  popupQuery.value = "";
  popupIdx.value = 0;
}

function onInputChange() {
  const el = inputEl.value;
  if (!el) return;
  const caret = el.selectionStart ?? draft.value.length;
  const before = draft.value.slice(0, caret);
  // 匹配行首或空白后的 `/xxx` 或 `@xxx`
  const m = /(?:^|\s)([/@])([^\s/@]*)$/.exec(before);
  if (!m) {
    if (!pickerManual.value) closePopup();
    return;
  }
  const trigger = m[1];
  const q = m[2];
  popupStart.value = caret - q.length - 1;
  popupQuery.value = q;
  popupIdx.value = 0;
  pickerManual.value = false;
  skillDrawerOpen.value = false;
  if (trigger === "/") {
    popupMode.value = "slash";
    if (!skills.value.length) void loadSkillList();
  } else {
    popupMode.value = "file";
    fileTab.value = "all";
    void refreshFileHits(q);
  }
}

async function refreshFileHits(q: string) {
  const seq = ++fileSearchSeq;
  const ql = q.trim().toLowerCase();
  const list: { name: string; path: string; cur?: boolean; kind: "code" | "note" }[] = [];
  const pushItem = (item: { name: string; path: string; cur?: boolean; kind: "code" | "note" }) => {
    if (!list.some((x) => x.path === item.path)) list.push(item);
  };

  if (editor.activePath) {
    const isMd = editor.activePath.toLowerCase().endsWith(".md");
    const kind = isMd ? "note" : "code";
    const tabOk = fileTab.value === "all" || fileTab.value === kind;
    const nm = editor.activePath.split("/").pop() || editor.activePath;
    if (tabOk && (!ql || editor.activePath.toLowerCase().includes(ql) || nm.toLowerCase().includes(ql))) {
      pushItem({ name: nm, path: editor.activePath, cur: true, kind });
    }
  }

  // 笔记 (.md)：直读 notesIndex 内存镜像，毫秒响应
  if (fileTab.value === "all" || fileTab.value === "note") {
    const sortedNotes = [...notesIndex.notes].sort((a, b) => b.mtime - a.mtime);
    for (const n of sortedNotes) {
      if (ql && !n.title.toLowerCase().includes(ql) && !n.path.toLowerCase().includes(ql)) continue;
      pushItem({ name: n.title || n.path.split("/").pop() || n.path, path: n.path, kind: "note" });
      if (list.length >= (fileTab.value === "note" ? 32 : 10)) break;
    }
  }

  // 工作区代码文件：走 Rust 索引搜索
  if (fileTab.value === "all" || fileTab.value === "code") {
    try {
      const hits = await api.codeFileSearch(q || "", 24);
      if (seq !== fileSearchSeq) return;
      for (const h of hits) {
        const isMd = h.path.toLowerCase().endsWith(".md");
        if (fileTab.value === "code" && isMd) continue;
        pushItem({ name: h.name, path: h.path, kind: isMd ? "note" : "code" });
      }
    } catch {
      /* 索引未就绪时仅展示已收集项 */
    }
  }
  if (seq === fileSearchSeq) fileHits.value = list;
}

function stripPopupToken() {
  const el = inputEl.value;
  const caret = el?.selectionStart ?? draft.value.length;
  draft.value = draft.value.slice(0, popupStart.value) + draft.value.slice(caret);
  void nextTick(() => {
    if (!el) return;
    el.focus();
    el.selectionStart = el.selectionEnd = popupStart.value;
  });
}

function applySlashItem(item: SlashItem) {
  stripPopupToken();
  closePopup();
  if (item.skill) {
    if (!isSkillAttached(item.skill.id)) {
      attachedSkills.value = [...attachedSkills.value, item.skill];
    }
    return;
  }
  switch (item.builtin) {
    case "compact":
      void agent.compact();
      break;
    case "new":
      agent.newSession();
      break;
    case "skills":
      skillDrawerOpen.value = true;
      void loadSkillList(true);
      break;
    case "file":
      triggerFilePicker();
      break;
    case "image":
      imageInputEl.value?.click();
      break;
    case "model":
      emit("open-engine");
      break;
    case "review":
      void runSlashReview();
      break;
    case "errors":
      void runSlashErrors();
      break;
    case "explain":
      void runSlashExplain();
      break;
  }
}

async function runSlashReview() {
  if (agent.streaming) return;
  try {
    const st = await api.vcsStatus(vault.vcsPreferred || null);
    const list = st.files.filter((f) => f.path !== ".easyide" && !f.path.startsWith(".easyide/"));
    if (!list.length) {
      ui.notify("当前工作区没有未提交的变更", "info");
      return;
    }
    const summary = list.slice(0, 25).map((f) => `${f.status} ${f.path}`).join("\n");
    const diffs = await Promise.all(
      list
        .filter((f) => f.status !== "?")
        .slice(0, 6)
        .map(async (f) => {
          try {
            const d = await api.vcsDiff(f.path, vault.vcsPreferred || null);
            return d ? `### ${f.path}\n${d.slice(0, 1200)}` : "";
          } catch {
            return "";
          }
        }),
    );
    const diffText = diffs.filter(Boolean).join("\n\n").slice(0, 6000);
    await agent.run(
      diffText
        ? `请审查当前工作区的未提交变更，按「潜在 Bug / 边界与安全 / 性能与可读性 / 修改建议」输出简洁审查报告：\n\n变更文件：\n${summary}\n\n\`\`\`diff\n${diffText}\n\`\`\``
        : `请审查当前工作区待提交的变更文件并提示风险：\n\n${summary}`,
    );
  } catch (e) {
    ui.notify(`读取版本控制变更失败：${e}`, "error");
  }
}

async function runSlashErrors() {
  if (agent.streaming) return;
  const probs = consoleStore.runs.flatMap((r) => r.problems);
  const tail = consoleStore.tail.trim();
  if (!probs.length && !tail) {
    ui.notify("当前控制台暂无报错或输出记录", "info");
    return;
  }
  const listStr = probs
    .slice(0, 16)
    .map((p, i) => `${i + 1}. ${p.loc ? `[${p.loc}] ` : ""}${p.msg}`)
    .join("\n");
  const prompt = listStr
    ? `请帮我定位并修复当前控制台的 ${probs.length} 条问题：\n\n${listStr}\n\n最近控制台尾部日志：\n\`\`\`\n${tail.slice(-2000)}\n\`\`\``
    : `请帮我分析以下控制台日志中的报错原因并给出具体修复方案：\n\`\`\`\n${tail.slice(-3000)}\n\`\`\``;
  await agent.run(prompt);
}

async function runSlashExplain() {
  if (agent.streaming) return;
  if (agent.contextSelection) {
    await agent.run("请简明解读选中的这段代码逻辑、关键依赖与潜在风险。");
    return;
  }
  if (!editor.activePath) {
    ui.notify("请先打开需要解读的文件", "info");
    return;
  }
  const name = editor.activePath.split("/").pop() || editor.activePath;
  await agent.run(`请解读当前打开的文件 \`${editor.activePath}\`（${name}）的核心职责、关键数据流与潜在改进点。`);
}

function applyFileItem(f: { name: string; path: string; kind: "code" | "note" }, ev?: MouseEvent) {
  if (pickerManual.value) {
    if (isFileAttached(f.path)) {
      removeFile(f.path);
    } else {
      attachFile({ name: f.name, path: f.path, kind: f.kind });
    }
    // 手动打开选择器时支持连续多选（按住 Ctrl 或点击笔记列表可直接连续勾选）
    if (!ev?.ctrlKey && !ev?.metaKey) {
      closePopup();
      inputEl.value?.focus();
    }
    return;
  }
  stripPopupToken();
  closePopup();
  attachFile({ name: f.name, path: f.path, kind: f.kind });
}

function onPickerKeydown(e: KeyboardEvent) {
  const len = fileItems.value.length;
  if (e.key === "Escape") {
    e.preventDefault();
    closePopup();
    inputEl.value?.focus();
  } else if (e.key === "ArrowDown" && len > 0) {
    e.preventDefault();
    popupIdx.value = (popupIdx.value + 1) % len;
  } else if (e.key === "ArrowUp" && len > 0) {
    e.preventDefault();
    popupIdx.value = (popupIdx.value - 1 + len) % len;
  } else if (e.key === "Enter" && len > 0) {
    e.preventDefault();
    applyFileItem(fileItems.value[popupIdx.value]);
  }
}

function onKeydown(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
    e.preventDefault();
    closePopup();
    send();
    return;
  }
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "i") {
    e.preventDefault();
    return;
  }
  if (!popupMode.value) return;
  const len = popupMode.value === "slash" ? slashItems.value.length : fileItems.value.length;
  if (e.key === "Escape") {
    e.preventDefault();
    closePopup();
  } else if (e.key === "ArrowDown" && len > 0) {
    e.preventDefault();
    popupIdx.value = (popupIdx.value + 1) % len;
  } else if (e.key === "ArrowUp" && len > 0) {
    e.preventDefault();
    popupIdx.value = (popupIdx.value - 1 + len) % len;
  } else if ((e.key === "Enter" || e.key === "Tab") && len > 0) {
    e.preventDefault();
    if (popupMode.value === "slash") {
      applySlashItem(slashItems.value[popupIdx.value]);
    } else {
      applyFileItem(fileItems.value[popupIdx.value]);
    }
  }
}

async function addImages(files: Iterable<File | Blob>) {
  const runner = await import("../../lib/agentRunner");
  for (const f of files) {
    if (attachedImages.value.length >= 4) {
      ui.notify("单条消息最多附加 4 张图片", "info");
      break;
    }
    try {
      const img = await runner.compressImageFile(f);
      attachedImages.value = [...attachedImages.value, img];
    } catch (e) {
      ui.notify(`图片处理失败：${String(e)}`, "error");
    }
  }
}

async function onPaste(e: ClipboardEvent) {
  const items = e.clipboardData?.items;
  if (!items) return;
  const imgs: File[] = [];
  for (const it of Array.from(items)) {
    if (it.type.startsWith("image/")) {
      const f = it.getAsFile();
      if (f) imgs.push(f);
    }
  }
  if (imgs.length > 0) {
    e.preventDefault();
    await addImages(imgs);
  }
}

async function onImagePicked(e: Event) {
  const input = e.target as HTMLInputElement;
  if (input.files && input.files.length > 0) {
    await addImages(Array.from(input.files));
    input.value = "";
  }
}

async function onDrop(e: DragEvent) {
  dragOver.value = false;
  // 1) 接收从左侧文件树 / 笔记列表拖入的项目文件、目录或笔记
  const rawTree = e.dataTransfer?.getData("application/x-easyide-path");
  if (rawTree) {
    try {
      const parsed = JSON.parse(rawTree);
      const list: AgentFileAttachment[] = Array.isArray(parsed) ? parsed : [parsed];
      let added = 0;
      for (const item of list) {
        if (item && typeof item.path === "string" && item.path) {
          attachFile({
            name: item.name || item.path.split("/").pop() || item.path,
            path: item.path,
            isDir: !!item.isDir,
            kind: item.kind,
          });
          added++;
        }
      }
      if (added > 0) {
        ui.notify(`已将 ${added} 项加入 AI 对话上下文`, "success");
        inputEl.value?.focus();
        return;
      }
    } catch {
      /* 忽略异常拖拽载荷 */
    }
  }
  // 2) 接收操作系统拖入的图片或本地文本文件
  const files = Array.from(e.dataTransfer?.files ?? []);
  if (!files.length) return;
  const imgs: File[] = [];
  for (const f of files) {
    if (f.type.startsWith("image/")) {
      imgs.push(f);
    } else if (f.size <= 256 * 1024) {
      try {
        const text = await f.text();
        attachFile({ name: f.name, path: f.name, content: text });
      } catch {
        /* 忽略不可读文件 */
      }
    } else {
      ui.notify(`文件 ${f.name} 超过 256KB，请改用 @ 引用工作区路径`, "info");
    }
  }
  if (imgs.length) await addImages(imgs);
}

function send() {
  if (!canSend.value || agent.streaming) return;
  if (agent.localEngine && attachedImages.value.length) {
    ui.notify("本地 CLI 和 ACP 对话仅支持文本，请移除图片或切换到多模态模型。", "info");
    return;
  }
  const text = draft.value.trim();
  // 直接输入独立 `/compact` 或 `/new` 时立刻执行内置指令
  if (!attachedSkills.value.length && !attachedFiles.value.length && !attachedImages.value.length) {
    if (text === "/compact") {
      draft.value = "";
      void agent.compact();
      return;
    }
    if (text === "/new" || text === "/clear") {
      draft.value = "";
      agent.newSession();
      return;
    }
  }
  const opts = {
    skills: [...attachedSkills.value],
    files: [...attachedFiles.value],
    images: [...attachedImages.value],
  };
  draft.value = "";
  attachedSkills.value = [];
  attachedFiles.value = [];
  attachedImages.value = [];
  closePopup();
  skillDrawerOpen.value = false;
  void agent.run(text, opts);
}

function drainQueuedFiles() {
  if (!agent.queuedFiles.length) return;
  const batch = agent.queuedFiles.splice(0, agent.queuedFiles.length);
  for (const f of batch) attachFile(f);
  void nextTick(() => inputEl.value?.focus());
}

watch(
  () => agent.queuedFiles.length,
  () => drainQueuedFiles(),
  { immediate: true },
);

watch(
  () => vault.root,
  () => {
    attachedSkills.value = [];
    attachedFiles.value = [];
    attachedImages.value = [];
    void loadSkillList(true);
  },
);

function onFocusAiInput() {
  void nextTick(() => inputEl.value?.focus());
}

onMounted(() => {
  drainQueuedFiles();
  void loadSkillList();
  window.addEventListener("emd-focus-ai-input", onFocusAiInput);
});

onUnmounted(() => {
  window.removeEventListener("emd-focus-ai-input", onFocusAiInput);
});
</script>

<style scoped>
.ag-input-area {
  position: relative;
  border-top: 1px solid var(--background-modifier-border);
  padding: 8px;
  display: flex;
  flex-direction: column;
  gap: 6px;
  flex-shrink: 0;
}
.ag-input-area.is-drag {
  outline: 1px dashed var(--interactive-accent);
  outline-offset: -3px;
  background: var(--interactive-accent-hover-alt);
}
.ag-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
}
.ag-chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 22px;
  padding: 0 8px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  white-space: nowrap;
  transition: background var(--anim-hover), color var(--anim-hover), border-color var(--anim-hover), transform var(--anim-press);
}
.ag-chip:hover:not(:disabled) {
  color: var(--text-normal);
  border-color: var(--background-modifier-border-hover);
}
.ag-chip:active:not(:disabled) {
  transform: scale(0.96);
}
.ag-chip:disabled {
  opacity: 0.45;
}
.ag-chip.is-recipe {
  border-color: var(--interactive-accent);
  color: var(--text-normal);
}

/* `/` 与 `@` 悬浮补全弹窗 */
.ag-pop,
.ag-drawer {
  position: absolute;
  left: 8px;
  right: 8px;
  bottom: calc(100% + 4px);
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  box-shadow: var(--shadow-l2);
  display: flex;
  flex-direction: column;
  overflow: hidden;
  z-index: 30;
  animation: ag-pop-in var(--dur-fast) var(--anim-ease-out);
}
@keyframes ag-pop-in {
  from {
    opacity: 0;
    transform: translateY(4px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}
.ag-pop-head,
.ag-drawer-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 6px 9px;
  border-bottom: 1px solid var(--background-modifier-border);
  font-size: 11px;
  color: var(--text-muted);
}
.ag-pop-hint {
  color: var(--text-faint);
  font-size: 10px;
}
.ag-pop-list,
.ag-drawer-list {
  max-height: 220px;
  overflow-y: auto;
  padding: 4px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.ag-pop-row {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 5px 7px;
  border-radius: var(--radius-s);
  color: var(--text-normal);
  font-size: var(--font-ui-smaller);
  text-align: left;
  transition: background var(--anim-hover);
}
.ag-pop-row.is-sel,
.ag-pop-row:hover {
  background: var(--background-modifier-hover);
}
.ag-pop-row.is-picked {
  background: var(--interactive-accent-hover-alt);
}
.ag-pop-search-wrap {
  padding: 5px 6px 2px;
}
.ag-pop-search-wrap .ag-drawer-search {
  width: 100%;
  margin: 0;
}
.ag-pop-ic {
  color: var(--interactive-accent);
  flex-shrink: 0;
}
.ag-pop-cmd {
  font-family: var(--font-mono);
  font-weight: 600;
  color: var(--text-normal);
  flex-shrink: 0;
}
.ag-pop-tag {
  padding: 0 5px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  color: var(--text-muted);
  font-size: 10px;
  line-height: 15px;
  flex-shrink: 0;
}
.ag-pop-tag.is-proj {
  border-color: var(--interactive-accent);
  color: var(--interactive-accent);
}
.ag-pop-tag.is-sys {
  color: var(--text-faint);
}
.ag-pop-desc {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text-faint);
}
.ag-mono {
  font-family: var(--font-mono);
}
.ag-pop-empty {
  padding: 12px 8px;
  text-align: center;
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
}

/* 技能库抽屉 */
.ag-drawer-title {
  font-weight: 600;
  color: var(--text-normal);
  flex-shrink: 0;
}
.ag-drawer-tabs {
  display: flex;
  gap: 3px;
  flex: 1;
  min-width: 0;
  overflow-x: auto;
}
.ag-src-tab {
  height: 20px;
  padding: 0 6px;
  border-radius: var(--radius-s);
  font-size: 10px;
  color: var(--text-muted);
  white-space: nowrap;
  transition: background var(--anim-hover), color var(--anim-hover);
}
.ag-src-tab:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ag-src-tab.is-on {
  background: var(--interactive-accent-hover-alt);
  color: var(--interactive-accent);
  font-weight: 600;
}
.ag-mini-ic {
  width: 20px;
  height: 20px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  flex-shrink: 0;
}
.ag-mini-ic:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ag-drawer-search {
  margin: 6px 6px 2px;
  height: 26px;
  font-size: var(--font-ui-smaller);
}
.ag-skill-row {
  width: 100%;
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 6px 8px;
  border-radius: var(--radius-s);
  text-align: left;
  transition: background var(--anim-hover);
}
.ag-skill-row:hover {
  background: var(--background-modifier-hover);
}
.ag-skill-row.is-picked {
  background: var(--interactive-accent-hover-alt);
}
.ag-skill-top {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: var(--font-ui-smaller);
}
.ag-skill-ok {
  margin-left: auto;
  color: var(--text-success);
}
.ag-skill-desc {
  font-size: 11px;
  color: var(--text-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 附件与图片预览条 */
.ag-att-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 5px;
}
.ag-att-pill {
  max-width: 100%;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 22px;
  padding: 0 5px 0 7px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-normal);
  font-size: var(--font-ui-smaller);
}
.ag-att-pill.is-skill {
  border-color: var(--interactive-accent);
  background: var(--interactive-accent-hover-alt);
  color: var(--interactive-accent);
}
.ag-att-pill.is-sel {
  background: var(--interactive-accent-hover-alt);
}
.ag-att-txt {
  font-family: var(--font-mono);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 180px;
}
.ag-att-x {
  width: 15px;
  height: 15px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-faint);
}
.ag-att-x:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ag-img-thumb {
  position: relative;
  width: 38px;
  height: 38px;
  border-radius: var(--radius-s);
  overflow: hidden;
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
}
.ag-img-thumb img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}
.ag-img-x {
  position: absolute;
  top: 1px;
  right: 1px;
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: var(--background-secondary);
  color: var(--text-normal);
  display: flex;
  align-items: center;
  justify-content: center;
}

/* 整合式对话输入卡（Obsidian 风格边框 + 聚焦高亮） */
.ag-composer-box {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 7px;
  border-radius: var(--radius-m);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  transition: border-color var(--anim-hover);
}
.ag-composer-box:focus-within {
  border-color: var(--interactive-accent);
}
.ag-att-pill.is-note {
  border-color: var(--interactive-accent);
  color: var(--text-normal);
}
.ag-input {
  width: 100%;
  resize: none;
  padding: 2px 3px;
  border: none;
  outline: none;
  background: transparent;
  color: var(--text-normal);
  font-size: var(--font-ui-size);
  line-height: 1.5;
  user-select: text;
  -webkit-user-select: text;
}
.ag-input:focus {
  border-color: transparent;
}
.ag-input-actions {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding-top: 5px;
  border-top: 1px solid var(--background-modifier-border);
}
.ag-bar-left {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-wrap: wrap;
}
.ag-bar-btn {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  height: 24px;
  padding: 0 7px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  transition: background var(--anim-hover), color var(--anim-hover), border-color var(--anim-hover), transform var(--anim-press);
}
.ag-bar-btn:hover:not(:disabled),
.ag-bar-btn.is-on {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
  border-color: var(--background-modifier-border-hover);
}
.ag-bar-btn.is-warn {
  border-color: var(--interactive-accent);
  color: var(--interactive-accent);
}
.ag-bar-btn:active:not(:disabled) {
  transform: scale(0.96);
}
.ag-bar-btn:disabled {
  opacity: 0.45;
}
.ag-bar-cnt {
  padding: 0 4px;
  border-radius: var(--radius-s);
  background: var(--interactive-accent-hover-alt);
  color: var(--interactive-accent);
  font-size: 10px;
  line-height: 14px;
}
.ag-hidden {
  display: none;
}
@media (hover: none) {
  .ag-chip:active:not(:disabled),
  .ag-bar-btn:active:not(:disabled) {
    transform: none;
  }
}
</style>
