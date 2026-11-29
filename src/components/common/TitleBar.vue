<template>
  <div class="titlebar">
    <div class="titlebar-left">
      <span class="titlebar-name">EasyIDE</span>
      <button
        v-if="vaultName"
        ref="vaultBtn"
        class="titlebar-vault-btn"
        :title="t('vs.switch')"
        @pointerdown.stop
        @click="toggleVaultMenu"
      >
        <span class="titlebar-vault-prefix">{{ t("vs.prefix") }}</span>{{ vaultName }}
        <Icon name="chevron-down" :size="10" class="titlebar-vault-caret" />
      </button>
      <button
        v-if="vaultName"
        class="titlebar-open-btn"
        title="打开新目录（支持在独立新窗口打开）"
        @pointerdown.stop
        @click="triggerOpenDir"
      >
        <Icon name="folder-open" :size="13" />
      </button>
    </div>

    <!-- 项目切换与多窗口菜单（懒加载，不占首屏包） -->
    <VaultSwitchMenu
      v-if="vaultMenuMounted"
      :open="vaultMenuOpen"
      :anchor="vaultBtn ?? null"
      :pick-seq="pickDirSeq"
      @close="vaultMenuOpen = false"
    />

    <!-- 全局搜索入口：仅已打开项目时展示搜索框，欢迎页保持整行可拖拽 -->
    <div class="titlebar-search" data-tauri-drag-region>
      <div
        v-if="vault.opened"
        class="ts-box"
        :title="t('tb.searchTitle')"
        @pointerdown.stop
        @click="openSearch"
      >
        <Icon name="search" :size="13" />
        <span class="ts-hint">{{ t("tb.searchHint") }}</span>
        <span class="ts-kbd">{{ t("tb.searchKbd") }}</span>
      </div>
    </div>

    <div class="titlebar-drag" data-tauri-drag-region />
    <div class="titlebar-controls">
      <button class="tb-btn" :title="t('tb.min')" @click="minimize">
        <Icon name="minus" :size="14" />
      </button>
      <button class="tb-btn" :title="t('tb.max')" @click="toggleMax">
        <Icon name="square" :size="12" />
      </button>
      <button class="tb-btn tb-close" :title="t('c.close')" @click="closeWin">
        <Icon name="x" :size="14" />
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import Icon from "./Icon.vue";
import { useVaultStore } from "../../stores/vault";
import { useUiStore } from "../../stores/ui";
import { t } from "../../i18n";

const VaultSwitchMenu = defineAsyncComponent(() => import("./VaultSwitchMenu.vue"));

const vault = useVaultStore();
const ui = useUiStore();
const vaultMenuMounted = ref(false);
const vaultMenuOpen = ref(false);
const pickDirSeq = ref(0);
const vaultBtn = ref<HTMLElement>();

const vaultName = computed(() => {
  if (!vault.opened || !vault.root) return "";
  const parts = vault.root.replace(/\\/g, "/").split("/");
  return parts[parts.length - 1] || vault.root;
});

onMounted(async () => {
  await vault.loadVaultList();
});

function toggleVaultMenu() {
  vaultMenuMounted.value = true;
  vaultMenuOpen.value = !vaultMenuOpen.value;
}

function triggerOpenDir() {
  vaultMenuMounted.value = true;
  vaultMenuOpen.value = false;
  pickDirSeq.value++;
}

function openSearch() {
  ui.openSearch("content");
}

const win = getCurrentWindow();
const minimize = () => win.minimize();
const toggleMax = () => win.toggleMaximize();
const closeWin = () => win.close();
</script>

<style scoped>
.titlebar {
  height: var(--titlebar-height);
  display: flex;
  align-items: stretch;
  background: var(--titlebar-background);
  border-bottom: 1px solid var(--background-modifier-border);
  user-select: none;
  flex-shrink: 0;
}
.titlebar-left {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 12px;
  color: var(--text-muted);
  font-size: var(--font-ui-size);
  flex-shrink: 0;
}
.titlebar-name {
  color: var(--text-normal);
  font-weight: 600;
  letter-spacing: 0.02em;
}
.titlebar-vault-btn {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  padding: 3px 10px;
  border-radius: var(--radius-s);
  font-size: var(--font-ui-size);
  font-weight: 600;
  color: var(--text-normal);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  transition: background var(--anim-fast);
}
.titlebar-vault-btn:hover {
  background: var(--background-modifier-hover);
  border-color: var(--background-modifier-border-hover);
}
.titlebar-vault-prefix {
  font-weight: 400;
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
}
.titlebar-vault-caret {
  opacity: 0.6;
}
.titlebar-open-btn {
  width: 24px;
  height: 24px;
  border-radius: var(--radius-s);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.titlebar-open-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.titlebar-open-btn:active {
  transform: scale(0.94);
}
@media (hover: none) {
  .titlebar-open-btn:active {
    transform: none;
  }
}
.titlebar-search {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 4px 12px;
}
.ts-box {
  width: min(360px, 100%);
  height: 26px;
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 0 10px;
  border-radius: var(--radius-m);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-faint);
  cursor: pointer;
  transition: border-color var(--anim-fast), background var(--anim-fast);
}
.ts-box:hover {
  border-color: var(--background-modifier-border-hover);
  background: var(--background-primary-alt);
}
.ts-hint {
  flex: 1;
  font-size: var(--font-ui-smaller);
  text-align: left;
}
.ts-kbd {
  font-size: 10px;
  padding: 1px 5px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  color: var(--text-faint);
  white-space: nowrap;
}
.titlebar-drag {
  flex: 0 1 40px;
}
.titlebar-controls {
  display: flex;
}
.tb-btn {
  width: 46px;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.tb-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
/* 窗口控件用更轻的按压缩放，避免过度反馈 */
.tb-btn:active {
  transform: scale(0.92);
}
@media (hover: none) {
  .tb-btn:active {
    transform: none;
  }
}
.tb-close:hover {
  background: var(--window-close);
  color: var(--text-on-accent);
}
</style>
