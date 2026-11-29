<template>
  <DropdownMenu
    :open="open"
    :anchor="anchor"
    align="left"
    :title="t('vs.switch')"
    @close="emit('close')"
  >
    <div class="vsm-list">
      <div
        v-for="v in vault.vaultList"
        :key="v.path"
        class="vsm-row"
        :class="{ 'is-current': v.path === vault.root }"
      >
        <button class="vsm-main" :title="v.path" @click="onPickProject(v.path)">
          <Icon :name="v.path === vault.root ? 'check' : 'book'" :size="13" />
          <span class="vsm-info">
            <span class="vsm-name">{{ v.name }}</span>
            <span class="vsm-path">{{ v.path }}</span>
          </span>
        </button>
        <button
          class="vsm-new-btn"
          title="在独立新窗口中打开"
          @click.stop="launchNewWindow(v.path)"
        >
          <Icon name="external-link" :size="12" />
        </button>
      </div>
    </div>

    <div class="emd-dd-sep" />

    <button class="vsm-act" @click="pickFolderFromDisk">
      <Icon name="folder-open" :size="13" />
      <span>打开新目录…</span>
    </button>
    <button class="vsm-act" @click="launchNewWindow(null)">
      <Icon name="plus" :size="13" />
      <span>新建独立窗口</span>
    </button>
    <button class="vsm-act" @click="backToWelcome">
      <Icon name="chevron-left" :size="13" />
      <span>{{ t("vs.back") }}</span>
    </button>

    <div class="emd-dd-sep" />
    <div class="vsm-mode" title="点击项目或打开新目录时的默认窗口策略">
      <span class="vsm-mode-lbl">打开方式</span>
      <div class="vsm-mode-pills">
        <button
          v-for="opt in MODE_OPTS"
          :key="opt.id"
          class="vsm-pill"
          :class="{ 'is-on': openMode === opt.id }"
          @click="setOpenMode(opt.id)"
        >
          {{ opt.label }}
        </button>
      </div>
    </div>
  </DropdownMenu>

  <!-- 仿 IDEA「打开项目」窗口选择模态框 -->
  <teleport to="body">
    <transition name="emd-fade">
      <div v-if="promptTarget" class="vsm-mask" @pointerdown.self="promptTarget = null">
        <div class="vsm-modal" role="dialog" aria-modal="true" aria-label="打开项目">
          <div class="vsm-modal-hd">
            <Icon name="folder-open" :size="15" />
            <span>打开项目</span>
          </div>
          <p class="vsm-modal-desc">
            要在哪个窗口中打开「<strong>{{ targetName }}</strong>」？
          </p>
          <div class="vsm-modal-path" :title="promptTarget">{{ promptTarget }}</div>
          <label class="vsm-remember">
            <input v-model="rememberChoice" type="checkbox" />
            <span>记住我的选择（可在顶部项目菜单随时修改）</span>
          </label>
          <div class="vsm-modal-ft">
            <button class="emd-btn" @click="promptTarget = null">取消</button>
            <button class="emd-btn" @click="confirmChoice('current')">当前窗口</button>
            <button class="emd-btn emd-btn-accent" @click="confirmChoice('new')">
              <Icon name="external-link" :size="13" /> 新窗口（独立应用）
            </button>
          </div>
        </div>
      </div>
    </transition>
  </teleport>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import Icon from "./Icon.vue";
import DropdownMenu from "./DropdownMenu.vue";
import { useVaultStore } from "../../stores/vault";
import { useUiStore } from "../../stores/ui";
import { t } from "../../i18n";

type OpenProjectMode = "ask" | "new" | "current";

const MODE_KEY = "easyide-open-project-mode";
const MODE_OPTS: { id: OpenProjectMode; label: string }[] = [
  { id: "ask", label: "每次询问" },
  { id: "new", label: "新窗口" },
  { id: "current", label: "当前窗口" },
];

function loadMode(): OpenProjectMode {
  try {
    const v = localStorage.getItem(MODE_KEY);
    if (v === "new" || v === "current" || v === "ask") return v;
  } catch {
    /* 忽略 */
  }
  return "ask";
}

const props = defineProps<{
  open: boolean;
  anchor: HTMLElement | null;
  pickSeq?: number;
}>();
const emit = defineEmits<{ close: [] }>();

const vault = useVaultStore();
const ui = useUiStore();
const openMode = ref<OpenProjectMode>(loadMode());
const promptTarget = ref<string | null>(null);
const rememberChoice = ref(false);

const targetName = computed(() => {
  if (!promptTarget.value) return "";
  return baseName(promptTarget.value);
});

function baseName(p: string): string {
  const segs = p.replace(/\\/g, "/").replace(/\/+$/, "").split("/");
  return segs[segs.length - 1] || p;
}

function setOpenMode(mode: OpenProjectMode) {
  openMode.value = mode;
  try {
    localStorage.setItem(MODE_KEY, mode);
  } catch {
    /* 忽略 */
  }
}

watch(
  () => props.open,
  (v) => {
    if (v) void vault.loadVaultList();
  },
  { immediate: true },
);

watch(
  () => props.pickSeq,
  (v, old) => {
    if (v && v !== old) {
      void pickFolderFromDisk();
    }
  },
  { immediate: true },
);

watch(promptTarget, (val) => {
  if (val) {
    rememberChoice.value = false;
    window.addEventListener("keydown", onModalKey);
  } else {
    window.removeEventListener("keydown", onModalKey);
  }
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onModalKey);
});

function onModalKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.preventDefault();
    promptTarget.value = null;
  }
}

async function onPickProject(path: string) {
  emit("close");
  if (path === vault.root) return;
  await dispatchOpenDir(path);
}

async function pickFolderFromDisk() {
  emit("close");
  try {
    const { open: openDialog } = await import("@tauri-apps/plugin-dialog");
    const dir = await openDialog({ directory: true, title: t("vp.pickOpen") });
    if (typeof dir === "string" && dir) {
      await dispatchOpenDir(dir);
    }
  } catch (e) {
    ui.notify(`选择目录失败：${String(e)}`, "error");
  }
}

async function dispatchOpenDir(path: string) {
  if (!vault.opened) {
    await openInCurrentWindow(path);
    return;
  }
  if (openMode.value === "current") {
    await openInCurrentWindow(path);
    return;
  }
  if (openMode.value === "new") {
    await launchNewWindow(path);
    return;
  }
  promptTarget.value = path;
}

async function confirmChoice(choice: "current" | "new") {
  const path = promptTarget.value;
  promptTarget.value = null;
  if (!path) return;
  if (rememberChoice.value) {
    setOpenMode(choice);
  }
  if (choice === "new") {
    await launchNewWindow(path);
  } else {
    await openInCurrentWindow(path);
  }
}

async function openInCurrentWindow(path: string) {
  if (path === vault.root) return;
  try {
    if (vault.opened) await vault.close();
    await vault.open(path);
  } catch (e) {
    ui.notify(`打开目录失败：${String(e)}`, "error");
  }
}

async function launchNewWindow(path: string | null) {
  emit("close");
  try {
    await invoke("open_in_new_window", { path });
    ui.notify(
      path ? `已在独立新窗口中打开「${baseName(path)}」` : "已启动新的独立窗口",
      "success",
    );
  } catch (e) {
    ui.notify(`启动新窗口失败：${String(e)}`, "error");
  }
}

function backToWelcome() {
  emit("close");
  ui.view = "editor";
  void vault.close();
}
</script>

<style scoped>
.vsm-list {
  max-height: 240px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.vsm-row {
  display: flex;
  align-items: center;
  gap: 2px;
  border-radius: var(--radius-s);
}
.vsm-row:hover {
  background: var(--background-modifier-hover);
}
.vsm-row.is-current .vsm-main {
  color: var(--text-accent);
}
.vsm-main {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 6px 5px 10px;
  color: var(--text-normal);
  font-size: var(--font-ui-size);
  text-align: left;
  transition: transform var(--anim-press);
}
.vsm-main:active {
  transform: scale(0.98);
}
.vsm-info {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
}
.vsm-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 500;
}
.vsm-path {
  font-size: 11px;
  color: var(--text-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.vsm-new-btn {
  flex-shrink: 0;
  width: 24px;
  height: 24px;
  margin-right: 4px;
  border-radius: var(--radius-s);
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  opacity: 0;
  transition: opacity var(--anim-hover), background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.vsm-row:hover .vsm-new-btn,
.vsm-new-btn:focus-visible {
  opacity: 1;
}
.vsm-new-btn:hover {
  background: var(--background-primary);
  color: var(--text-accent);
}
.vsm-new-btn:active {
  transform: scale(0.94);
}
.vsm-act {
  display: flex;
  align-items: center;
  gap: 9px;
  width: 100%;
  padding: 6px 10px;
  border-radius: var(--radius-s);
  color: var(--text-normal);
  font-size: var(--font-ui-size);
  text-align: left;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.vsm-act:hover {
  background: var(--background-modifier-hover);
}
.vsm-act:active {
  transform: scale(0.98);
}
.vsm-mode {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 4px 8px 3px;
}
.vsm-mode-lbl {
  font-size: 11px;
  color: var(--text-faint);
  white-space: nowrap;
}
.vsm-mode-pills {
  display: inline-flex;
  gap: 2px;
  padding: 2px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
}
.vsm-pill {
  font-size: 11px;
  padding: 2px 6px;
  border-radius: 3px;
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.vsm-pill:hover {
  color: var(--text-normal);
}
.vsm-pill.is-on {
  background: var(--interactive-accent);
  color: var(--text-on-accent);
}
.vsm-pill:active {
  transform: scale(0.96);
}

/* 仿 IDEA 打开项目弹窗（Obsidian 风格模态） */
.vsm-mask {
  position: fixed;
  inset: 0;
  z-index: var(--z-modal);
  background: var(--background-modifier-cover);
  display: flex;
  align-items: center;
  justify-content: center;
}
.vsm-modal {
  width: 440px;
  max-width: calc(100vw - 32px);
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-l);
  box-shadow: var(--shadow-l2);
  padding: 18px 20px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.vsm-modal-hd {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 14px;
  font-weight: 600;
  color: var(--text-normal);
}
.vsm-modal-desc {
  margin: 0;
  font-size: var(--font-ui-size);
  color: var(--text-normal);
  line-height: 1.5;
}
.vsm-modal-path {
  font-family: var(--font-monospace);
  font-size: 12px;
  color: var(--text-muted);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-s);
  padding: 6px 10px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.vsm-remember {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  cursor: pointer;
  user-select: none;
}
.vsm-modal-ft {
  display: flex;
  justify-content: flex-end;
  align-items: center;
  gap: 8px;
  margin-top: 4px;
}
.vsm-modal-ft .emd-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.vsm-modal-ft .emd-btn:active {
  transform: scale(0.96);
}
@media (hover: none) {
  .vsm-main:active,
  .vsm-new-btn:active,
  .vsm-act:active,
  .vsm-pill:active,
  .vsm-modal-ft .emd-btn:active {
    transform: none;
  }
}
</style>
