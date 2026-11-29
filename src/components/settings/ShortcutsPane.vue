<template>
  <div class="sc-pane">
    <div class="sc-desc">{{ t("sc.desc") }}</div>
    <div class="sc-toolbar">
      <button class="emd-btn emd-btn-sm emd-btn-accent" @click="applyIdea">
        <Icon name="zap" :size="12" /> 套用 IDEA 键位方案
      </button>
      <button class="emd-btn emd-btn-sm" @click="resetDefault">
        <Icon name="refresh-cw" :size="12" /> {{ t("sc.resetAll") }}
      </button>
    </div>

    <div class="sc-group">
      <div class="sc-row2" v-for="a in actions" :key="a.id">
        <span class="sc-what" :class="{ 'is-conflict': conflicts[a.id] }">{{ a.label }}</span>
        <button
          class="sc-key-btn"
          :class="{ 'is-listening': listening === a.id, 'is-conflict': conflicts[a.id] }"
          @click="startListen(a.id)"
          @keydown="onCapture($event, a.id)"
        >
          <template v-if="listening === a.id">{{ t("sc.listening") }}</template>
          <template v-else>{{ kb.bindings[a.id] || a.def }}</template>
        </button>
        <button
          v-if="kb.bindings[a.id] !== normalize(a.def)"
          class="sc-reset"
          :title="t('sc.resetOne')"
          @click="kb.resetBinding(a.id)"
        >
          <Icon name="eraser" :size="12" />
        </button>
      </div>
    </div>

    <!-- 内置 IDEA 代码编辑器快捷键速查（无需配置，开箱即用） -->
    <div class="sc-idea-box">
      <div class="sc-idea-hd">内置 IDEA 编辑器与兼容别名（开箱即用）</div>
      <div class="sc-idea-grid">
        <div v-for="item in IDEA_EDITOR_CHEATS" :key="item.keys" class="sc-idea-item">
          <span class="sc-idea-lbl">{{ item.label }}</span>
          <code class="sc-idea-kbd">{{ item.keys }}</code>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import Icon from "../common/Icon.vue";
import { KB_ACTIONS, normalizeSeq, seqFromEvent, useKeybindingsStore } from "../../stores/keybindings";
import { useUiStore } from "../../stores/ui";
import { t } from "../../i18n";

const kb = useKeybindingsStore();
const ui = useUiStore();
const listening = ref("");

const IDEA_EDITOR_CHEATS = [
  { label: "全局搜索 (Search Everywhere)", keys: "双击 Shift" },
  { label: "最近文件与工具窗口 / 文件结构速跳", keys: "Ctrl+E / Ctrl+F12" },
  { label: "恢复刚关闭标签 / 上次编辑位置", keys: "Ctrl+Shift+T / Ctrl+Shift+Backspace" },
  { label: "切换行书签 / 打开书签列表", keys: "F11 / Shift+F11" },
  { label: "查找文件 / 关闭标签 / 打开设置", keys: "Ctrl+Shift+N / Ctrl+F4 / Ctrl+Alt+S" },
  { label: "导航后退 / 前进（跳转历史）", keys: "Ctrl+Alt+← / Ctrl+Alt+→" },
  { label: "左右切换编辑器标签", keys: "Alt+← / Alt+→" },
  { label: "文件内查找 / 替换 / 下一个", keys: "Ctrl+F / Ctrl+R / F3" },
  { label: "复制当前行或选区 / 删除当前行", keys: "Ctrl+D / Ctrl+Y" },
  { label: "语义递进扩选 / 缩选", keys: "Alt+Shift+→ / Alt+Shift+←" },
  { label: "下方 / 上方另起新行", keys: "Shift+Enter / Ctrl+Alt+Enter" },
  { label: "上移 / 下移当前行", keys: "Alt+Shift+↑ / ↓" },
  { label: "单行注释 / 块注释", keys: "Ctrl+/ / Ctrl+Shift+/" },
  { label: "跳转到定义 / 全项目查找引用", keys: "Alt+点击 (Ctrl+B) / Alt+F7" },
  { label: "复制引用（类名#方法 / 路径:行）", keys: "Ctrl+Alt+Shift+C" },
  { label: "整理缩进 / 折叠展开代码块", keys: "Ctrl+Alt+L / Ctrl+- / Ctrl+=" },
];

const actions = computed(() =>
  KB_ACTIONS.map((a) => ({ id: a.id, label: a.label(), def: a.def })),
);
const conflicts = computed(() => kb.conflicts());

const normalize = (seq: string) => normalizeSeq(seq);

const IDEA_PRESET: Record<string, string> = {
  fileSearch: "Ctrl+Shift+N",
  classSearch: "Ctrl+N",
  symbolSearch: "Ctrl+Shift+Alt+N",
  contentSearch: "Ctrl+Shift+F",
  gotoLine: "Ctrl+G",
  graph: "Ctrl+Shift+G",
  settings: "Ctrl+Alt+S",
  closeTab: "Ctrl+F4",
  locateFile: "Alt+F1",
  fileStructure: "Ctrl+F12",
  toggleProject: "Alt+1",
  toggleVcs: "Alt+9",
  toggleTerminal: "Alt+F12",
  runCurrent: "Shift+F10",
  debugCurrent: "Shift+F9",
  buildProject: "Ctrl+F9",
};

async function applyIdea() {
  await kb.applyPreset(IDEA_PRESET);
  ui.notify("已套用 IntelliJ IDEA 键位方案", "success");
}

async function resetDefault() {
  await kb.resetAll();
  ui.notify("已恢复默认快捷键", "info");
}

function startListen(id: string) {
  listening.value = id;
}

async function onCapture(e: KeyboardEvent, id: string) {
  if (listening.value !== id) return;
  e.preventDefault();
  e.stopPropagation();
  if (e.key === "Escape") {
    listening.value = "";
    return;
  }
  const seq = seqFromEvent(e);
  if (!seq) return; // 纯修饰键：继续等待
  const isShiftFn = /^shift\+f\d{1,2}$/.test(seq);
  if (!isShiftFn && (!seq.includes("+") || seq.startsWith("shift+"))) {
    // 至少要有一个主修饰（Ctrl / Alt），或 Shift+F1..F12，避免吃掉普通打字按键
    return;
  }
  listening.value = "";
  await kb.setBinding(id, seq);
}

// 失焦/点击别处取消监听
function onBlur() {
  listening.value = "";
}
onMounted(() => window.addEventListener("pointerdown", onBlur));
onUnmounted(() => window.removeEventListener("pointerdown", onBlur));
</script>

<style scoped>
.sc-pane {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.sc-desc {
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  line-height: 1.6;
}
.sc-toolbar {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
.sc-row2 {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 3px 0;
}
.sc-what {
  flex: 1;
  color: var(--text-muted);
  font-size: var(--font-ui-size);
}
.sc-what.is-conflict,
.sc-key-btn.is-conflict {
  color: var(--text-error);
}
.sc-key-btn {
  min-width: 150px;
  padding: 3px 10px;
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  border-bottom-width: 2px;
  border-radius: var(--radius-s);
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  color: var(--text-normal);
  text-align: center;
  transition: border-color var(--anim-hover), transform var(--anim-press);
}
.sc-key-btn:hover {
  border-color: var(--interactive-accent);
}
.sc-key-btn:active {
  transform: scale(0.96);
}
.sc-key-btn.is-listening {
  border-color: var(--interactive-accent);
  color: var(--interactive-accent);
  animation: sc-pulse var(--anim-loop) infinite;
}
@keyframes sc-pulse {
  50% {
    opacity: 0.55;
  }
}
.sc-reset {
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-faint);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.sc-reset:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.sc-reset:active {
  transform: scale(0.92);
}
@media (hover: none) {
  .sc-key-btn:active,
  .sc-reset:active {
    transform: none;
  }
}
.sc-idea-box {
  margin-top: 6px;
  padding: 10px 12px;
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  background: var(--background-primary);
}
.sc-idea-hd {
  font-size: var(--font-ui-smaller);
  font-weight: 600;
  color: var(--text-normal);
  margin-bottom: 8px;
}
.sc-idea-grid {
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.sc-idea-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  font-size: var(--font-ui-smaller);
}
.sc-idea-lbl {
  color: var(--text-muted);
}
.sc-idea-kbd {
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-normal);
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-s);
  padding: 1px 6px;
  white-space: nowrap;
}
</style>
