<template>
  <div class="vault-picker-shell">
    <TitleBar />
    <div class="vault-picker">
      <div class="vp-card">
        <div class="vp-logo">
          <svg viewBox="0 0 48 48" width="56" height="56">
            <rect x="4" y="4" width="40" height="40" rx="10" style="fill: var(--interactive-accent)" />
            <path
              d="M17 14h4v20h-4zM17 14h14v4H17zM17 23h11v4H17zM17 30h14v4H17z"
              style="fill: var(--text-on-accent)"
            />
          </svg>
        </div>
        <h1 class="vp-title">EasyIDE</h1>
        <p class="vp-sub">{{ t("vp.sub") }}</p>

        <div class="vp-list">
          <div class="emd-panel-header">
            <span>{{ t("vp.myVaults") }}</span>
          </div>
          <div v-if="vaultList.length === 0" class="vp-empty">
            {{ t("vp.empty") }}
          </div>
          <div
            v-for="v in vaultList"
            :key="v.path"
            class="emd-tree-item vp-item"
            @click="open(v.path)"
          >
            <Icon name="book" :size="16" />
            <span class="vp-name">{{ v.name }}</span>
            <span class="vp-path">{{ v.path }}</span>
            <button
              class="vp-act-btn vp-open-new"
              title="在独立新窗口中打开"
              @click.stop="openNewWindow(v.path)"
            >
              <Icon name="external-link" :size="12" />
            </button>
            <button class="vp-act-btn vp-remove" :title="t('vp.remove')" @click.stop="forget(v.path)">
              <Icon name="x" :size="12" />
            </button>
          </div>
        </div>

        <div class="vp-actions">
          <button class="emd-btn emd-btn-accent" @click="pickOpen">
            <Icon name="folder" :size="14" /> {{ t("vp.open") }}
          </button>
          <button class="emd-btn" @click="pickCreate">
            <Icon name="folder-plus" :size="14" /> {{ t("vp.create") }}
          </button>
          <button class="emd-btn" title="启动新的独立 EasyIDE 窗口" @click="openNewWindow(null)">
            <Icon name="external-link" :size="14" /> 新建独立窗口
          </button>
        </div>
        <div v-if="error" class="vp-error">{{ error }}</div>
      </div>

      <InputDialog
        v-if="creating"
        :title="t('vp.newName')"
        :placeholder="t('vp.namePh')"
        @confirm="doCreate"
        @cancel="creating = false"
      />
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, ref } from "vue";
import TitleBar from "../components/common/TitleBar.vue";
import Icon from "../components/common/Icon.vue";
import { useVaultStore } from "../stores/vault";
import { t } from "../i18n";

const InputDialog = defineAsyncComponent(() => import("../components/common/InputDialog.vue"));

const vault = useVaultStore();
const vaultList = computed(() => vault.vaultList);
const error = ref("");
const creating = ref(false);
const createParent = ref("");

onMounted(async () => {
  await vault.loadVaultList();
});

async function open(path: string) {
  error.value = "";
  try {
    await vault.open(path);
  } catch (e) {
    error.value = String(e);
  }
}

async function pickOpen() {
  const { open: openDialog } = await import("@tauri-apps/plugin-dialog");
  const dir = await openDialog({ directory: true, title: t("vp.pickOpen") });
  if (typeof dir === "string" && dir) await open(dir);
}

async function pickCreate() {
  const { open: openDialog } = await import("@tauri-apps/plugin-dialog");
  const dir = await openDialog({ directory: true, title: t("vp.pickCreate") });
  if (typeof dir === "string" && dir) {
    createParent.value = dir;
    creating.value = true;
  }
}

async function doCreate(name: string) {
  creating.value = false;
  const sep = createParent.value.includes("\\") ? "\\" : "/";
  const path = `${createParent.value.replace(/[\\/]+$/, "")}${sep}${name.trim()}`;
  error.value = "";
  try {
    await vault.create(path);
  } catch (e) {
    error.value = String(e);
  }
}

async function forget(path: string) {
  await vault.forget(path);
}

async function openNewWindow(path: string | null) {
  error.value = "";
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("open_in_new_window", { path });
  } catch (e) {
    error.value = String(e);
  }
}
</script>

<style scoped>
.vault-picker-shell {
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  background: var(--background-secondary);
}
.vault-picker {
  flex: 1;
  min-height: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--background-secondary);
}
.vp-card {
  width: 520px;
  max-width: 90vw;
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-l);
  padding: 28px;
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.vp-logo {
  display: flex;
  justify-content: center;
}
.vp-title {
  text-align: center;
  font-size: 22px;
  font-weight: 700;
  color: var(--text-normal);
}
.vp-sub {
  text-align: center;
  color: var(--text-muted);
  margin-top: -10px;
}
.vp-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  max-height: 240px;
  overflow-y: auto;
}
.vp-empty {
  color: var(--text-faint);
  padding: 12px 8px;
  text-align: center;
}
.vp-item {
  gap: 8px;
}
.vp-name {
  font-weight: 500;
}
.vp-path {
  flex: 1;
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.vp-act-btn {
  opacity: 0;
  color: var(--text-muted);
  padding: 4px;
  border-radius: var(--radius-s);
  transition: opacity var(--anim-hover), color var(--anim-hover), background var(--anim-hover), transform var(--anim-press);
}
.vp-item:hover .vp-act-btn {
  opacity: 1;
}
.vp-open-new:hover {
  color: var(--text-accent);
  background: var(--background-modifier-hover);
}
.vp-remove:hover {
  color: var(--text-error);
  background: var(--background-modifier-hover);
}
.vp-act-btn:active {
  transform: scale(0.94);
}
@media (hover: none) {
  .vp-act-btn:active {
    transform: none;
  }
}
.vp-actions {
  display: flex;
  justify-content: center;
  gap: 10px;
}
.vp-error {
  color: var(--text-error);
  text-align: center;
  font-size: var(--font-ui-smaller);
}
</style>
