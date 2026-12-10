<template>
  <div class="ab-head">
    <div class="ab-name">EasyIDE</div>
    <p class="ab-tagline">{{ t("st.about.tagline") }}</p>
  </div>

  <div class="st-row">
    <label>{{ t("st.about.version") }}</label>
    <span class="ab-value">v{{ version }}</span>
    <span v-if="info" class="ab-chip" :title="`匿名确定性灰度分组 #${info.cohort}（0–99，仅本地计算不上传设备信息）`">
      灰度分组 #{{ info.cohort }}
    </span>
  </div>

  <!-- 灰度增量更新模块（接入自建发布平台 DownloadCenter v0.2） -->
  <div class="ab-upd">
    <div class="ab-upd-head">
      <div class="ab-upd-title">
        <Icon name="rocket" :size="13" />
        <span>在线灰度增量更新</span>
      </div>
      <div class="ab-upd-ctrl">
        <select
          class="ab-sel"
          :value="channel"
          :disabled="checking || downloading"
          title="切换更新通道（stable 稳定版 / beta 测试版）"
          @change="onChannelChange"
        >
          <option value="stable">stable（稳定版）</option>
          <option value="beta">beta（测试版）</option>
        </select>
        <button
          class="emd-btn emd-btn-sm"
          :disabled="checking || downloading"
          @click="runCheck"
        >
          <span v-if="checking" class="ab-dots"><i /><i /><i /></span>
          <Icon v-else name="refresh-cw" :size="12" />
          <span>{{ checking ? "检查中" : "检查更新" }}</span>
        </button>
      </div>
    </div>

    <div class="ab-upd-opts">
      <label class="ab-chk">
        <input
          type="checkbox"
          :checked="autoCheck"
          @change="onAutoCheckChange"
        />
        <span>启动时后台静默检查更新</span>
      </label>
      <a class="ab-link ab-link-sm" :href="INSTALLER_URL" @click.prevent="openUrl(INSTALLER_URL)">
        <Icon name="download" :size="12" /> 官网直链安装包
      </a>
    </div>

    <!-- 检查状态与更新操作卡片 -->
    <div v-if="errMsg" class="ab-upd-box is-err">
      <Icon name="alert-triangle" :size="13" />
      <span>{{ errMsg }}</span>
    </div>

    <div v-else-if="staged" class="ab-upd-box is-ready">
      <div class="ab-upd-line">
        <strong>v{{ staged.version }} 已校验就绪</strong>
        <span class="ab-muted">
          增量下载 {{ formatBytes(staged.downloaded_bytes) }} · 复用本地 {{ formatBytes(staged.reused_bytes) }}
        </span>
      </div>
      <div class="ab-upd-actions">
        <button class="emd-btn emd-btn-sm emd-btn-accent" @click="confirmApplyRestart">
          <Icon name="refresh-cw" :size="12" /> 立即重启并更新
        </button>
      </div>
    </div>

    <div v-else-if="downloading && progress" class="ab-upd-box">
      <div class="ab-upd-line">
        <span>{{ progress.message }}</span>
        <span class="ab-muted">
          下载 {{ formatBytes(progress.downloaded_bytes) }} / 复用 {{ formatBytes(progress.reused_bytes) }}
        </span>
      </div>
      <div class="ab-pbar">
        <div class="ab-pbar-fill" :style="{ transform: `scaleX(${progressRatio})` }" />
      </div>
    </div>

    <div v-else-if="checkRes" class="ab-upd-box" :class="{ 'is-hit': checkRes.has_update }">
      <template v-if="checkRes.has_update">
        <div class="ab-upd-line">
          <strong>发现新版本 v{{ checkRes.latest_version }}</strong>
          <span class="ab-chip">灰度 {{ checkRes.rollout_percent }}%</span>
          <span class="ab-muted">{{ formatBytes(checkRes.total_size) }}</span>
        </div>
        <p v-if="checkRes.notes" class="ab-upd-notes">{{ checkRes.notes }}</p>
        <div class="ab-upd-actions">
          <button class="emd-btn emd-btn-sm emd-btn-accent" @click="runDownload">
            <Icon name="download" :size="12" /> 下载增量更新
          </button>
          <button
            v-if="checkRes.installer_url"
            class="emd-btn emd-btn-sm"
            @click="openUrl(checkRes.installer_url!)"
          >
            <Icon name="external-link" :size="12" /> 下载完整安装包
          </button>
        </div>
      </template>

      <template v-else-if="checkRes.channel_empty">
        <span class="ab-muted">当前 {{ checkRes.channel }} 通道暂无已发布的增量版本。</span>
      </template>

      <template v-else-if="!checkRes.eligible && checkRes.latest_version !== checkRes.current_version">
        <span class="ab-muted">
          线上最新为 v{{ checkRes.latest_version }}，当前灰度放量 {{ checkRes.rollout_percent }}%（你的分组 #{{ checkRes.bucket }} 暂未命中，放量扩大后将自动收到推送）。
        </span>
      </template>

      <template v-else>
        <span class="ab-ok">
          <Icon name="check" :size="13" /> 已是最新（v{{ checkRes.current_version }} · 通道 {{ checkRes.channel }}）
        </span>
      </template>
    </div>
  </div>

  <div class="st-row">
    <label>{{ t("st.about.boot") }}</label>
    <span class="ab-value">{{ bootMs ? bootMs + " ms" : "—" }}</span>
  </div>
  <div class="st-row">
    <label>{{ t("st.about.author") }}</label>
    <span class="ab-value ab-select">{{ AUTHOR }}</span>
  </div>
  <div class="st-row">
    <label>{{ t("st.about.email") }}</label>
    <span class="ab-value ab-select">{{ EMAIL }}</span>
    <button class="emd-btn" @click="copyEmail">
      <Icon :name="copied ? 'check' : 'copy'" :size="13" />
      {{ copied ? t("st.about.copied") : t("st.about.copy") }}
    </button>
  </div>
  <div class="st-row">
    <label>{{ t("st.about.repo") }}</label>
    <a class="ab-link" :href="REPO" @click.prevent="openUrl(REPO)">
      <Icon name="external-link" :size="13" /> github.com/FortC/Easy-IDE
    </a>
  </div>
  <div class="st-row">
    <label>作者主页</label>
    <a class="ab-link" :href="HOMEPAGE" @click.prevent="openUrl(HOMEPAGE)">
      <Icon name="external-link" :size="13" /> www.clblog.online
    </a>
  </div>
  <div class="st-row">
    <label>{{ t("st.about.license") }}</label>
    <span class="ab-value">MIT</span>
  </div>
  <p class="st-tip">{{ t("st.about.tip") }}</p>
</template>

<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { getVersion } from "@tauri-apps/api/app";
import type { UnlistenFn } from "@tauri-apps/api/event";
import Icon from "../common/Icon.vue";
import { useSettingsStore } from "../../stores/settings";
import { useEditorStore } from "../../stores/editor";
import { useUiStore } from "../../stores/ui";
import {
  applyUpdateAndRestart,
  checkForUpdate,
  downloadUpdate,
  formatBytes,
  getCachedUpdateCheck,
  getUpdaterInfo,
  onUpdaterProgress,
  type UpdateCheckResult,
  type UpdaterInfo,
  type UpdaterProgress,
  type UpdateStageSummary,
} from "../../lib/updater";
import { t } from "../../i18n";
import pkg from "../../../package.json";

const AUTHOR = "Caoyuhao";
const EMAIL = "1245507952@qq.com";
const REPO = "https://github.com/FortC/Easy-IDE";
const HOMEPAGE = "https://www.clblog.online";
const INSTALLER_URL = "https://www.clblog.online/dl/v1/installer/easy-ide/windows-x64/latest";

const settings = useSettingsStore();
const editor = useEditorStore();
const ui = useUiStore();

function openUrl(url: string) {
  window.open(url, "_blank");
}

const version = ref(pkg.version);
getVersion()
  .then((v) => (version.value = v))
  .catch(() => {});

const copied = ref(false);
const bootMs = ref("");
try {
  const raw = localStorage.getItem("easyide-boot-ms");
  if (raw) bootMs.value = raw;
} catch {
  /* 忽略 */
}
let timer: ReturnType<typeof setTimeout> | undefined;

async function copyEmail() {
  try {
    await navigator.clipboard.writeText(EMAIL);
    copied.value = true;
    clearTimeout(timer);
    timer = setTimeout(() => (copied.value = false), 2000);
  } catch {
    /* 忽略 */
  }
}

// ---- 灰度增量更新状态 ----
const info = ref<UpdaterInfo | null>(null);
const checkRes = ref<UpdateCheckResult | null>(getCachedUpdateCheck());
const progress = ref<UpdaterProgress | null>(null);
const staged = ref<UpdateStageSummary | null>(null);
const checking = ref(false);
const downloading = ref(false);
const errMsg = ref("");
let unlistenProgress: UnlistenFn | null = null;

const channel = computed(() => settings.data.update_channel || "stable");
const autoCheck = computed(() => settings.data.update_auto_check !== false);

const progressRatio = computed(() => {
  const p = progress.value;
  if (!p || p.total <= 0) return 0.1;
  return Math.max(0.05, Math.min(1, p.done / p.total));
});

async function onChannelChange(e: Event) {
  const next = (e.target as HTMLSelectElement).value || "stable";
  settings.data.update_channel = next;
  await settings.persist();
  checkRes.value = null;
  staged.value = null;
  errMsg.value = "";
  void runCheck();
}

async function onAutoCheckChange(e: Event) {
  settings.data.update_auto_check = (e.target as HTMLInputElement).checked;
  await settings.persist();
}

async function runCheck() {
  if (checking.value || downloading.value) return;
  checking.value = true;
  errMsg.value = "";
  try {
    checkRes.value = await checkForUpdate(channel.value);
  } catch (e) {
    errMsg.value = String(e);
  } finally {
    checking.value = false;
  }
}

async function runDownload() {
  if (downloading.value) return;
  downloading.value = true;
  errMsg.value = "";
  progress.value = {
    phase: "manifest",
    done: 0,
    total: 1,
    downloaded_bytes: 0,
    reused_bytes: 0,
    total_bytes: checkRes.value?.total_size ?? 0,
    message: "正在准备增量更新…",
  };
  try {
    staged.value = await downloadUpdate(channel.value);
    ui.notify(`EasyIDE v${staged.value.version} 增量包已校验就绪`, "success");
  } catch (e) {
    errMsg.value = String(e);
  } finally {
    downloading.value = false;
  }
}

async function confirmApplyRestart() {
  if (!staged.value) return;
  const ver = staged.value.version;
  const ok = await ui.confirm(
    `将保存所有已打开文件并重启 EasyIDE 以完成 v${ver} 更新。替换失败时会尝试恢复原版本；若中断后无法启动，请用官网安装包覆盖安装。确定继续？`,
    { title: `更新至 v${ver}`, confirmText: "立即重启更新" },
  );
  if (!ok) return;
  try {
    editor.flushLiveEditor();
    for (const path of [...editor.tabs]) {
      if (editor.tabDirty(path)) await editor.save(path);
    }
    if (editor.tabs.some((path) => editor.tabDirty(path))) {
      throw new Error("存在未保存的文件，请先保存后再更新");
    }
    await applyUpdateAndRestart();
  } catch (e) {
    errMsg.value = String(e);
    ui.notify(`启动更新替换失败：${String(e)}`, "error");
  }
}

onMounted(async () => {
  try {
    info.value = await getUpdaterInfo();
  } catch {
    /* 忽略 */
  }
  try {
    unlistenProgress = await onUpdaterProgress((p) => {
      progress.value = p;
    });
  } catch {
    /* 忽略 */
  }
});

onUnmounted(() => {
  unlistenProgress?.();
});
</script>

<style scoped>
.ab-head {
  padding: 10px 0 8px;
}
.ab-name {
  font-size: 20px;
  font-weight: 700;
  color: var(--text-normal);
}
.ab-tagline {
  margin-top: 4px;
  color: var(--text-muted);
}
.st-row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 0;
  border-bottom: 1px solid var(--background-modifier-border);
}
.st-row label:first-child {
  width: 190px;
  flex-shrink: 0;
  color: var(--text-muted);
}
.ab-value {
  color: var(--text-normal);
}
.ab-select {
  user-select: text;
}
.ab-chip {
  padding: 1px 6px;
  border-radius: var(--radius-s);
  background: var(--interactive-accent-hover-alt);
  color: var(--interactive-accent);
  font-size: 11px;
  font-family: var(--font-mono);
}
.ab-upd {
  margin: 10px 0 6px;
  padding: 10px 12px;
  border-radius: var(--radius-m);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.ab-upd-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}
.ab-upd-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-weight: 600;
  color: var(--text-normal);
}
.ab-upd-ctrl {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.ab-sel {
  height: 26px;
  padding: 0 8px;
  border-radius: var(--radius-s);
  font-size: var(--font-ui-smaller);
}
.ab-upd-opts {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}
.ab-chk {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  cursor: pointer;
  user-select: none;
}
.ab-upd-box {
  padding: 8px 10px;
  border-radius: var(--radius-s);
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: var(--font-ui-smaller);
}
.ab-upd-box.is-hit,
.ab-upd-box.is-ready {
  border-color: var(--interactive-accent);
}
.ab-upd-box.is-err {
  flex-direction: row;
  align-items: center;
  color: var(--text-error);
  border-color: var(--text-error);
}
.ab-upd-line {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  color: var(--text-normal);
}
.ab-upd-notes {
  margin: 0;
  color: var(--text-muted);
  line-height: 1.5;
  white-space: pre-wrap;
}
.ab-upd-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  padding-top: 2px;
}
.ab-pbar {
  height: 5px;
  border-radius: 3px;
  background: var(--background-modifier-hover);
  overflow: hidden;
}
.ab-pbar-fill {
  width: 100%;
  height: 100%;
  background: var(--interactive-accent);
  transform-origin: left center;
  transition: transform var(--anim-hover);
}
.ab-muted {
  color: var(--text-muted);
}
.ab-ok {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--text-success);
}
.ab-dots {
  display: inline-flex;
  gap: 3px;
  align-items: center;
}
.ab-dots i {
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background: currentColor;
  animation: ab-p var(--anim-loop) infinite;
}
.ab-dots i:nth-child(2) {
  animation-delay: 0.15s;
}
.ab-dots i:nth-child(3) {
  animation-delay: 0.3s;
}
@keyframes ab-p {
  0%, 60%, 100% { opacity: 0.25; }
  30% { opacity: 1; }
}
.st-tip {
  color: var(--text-muted);
  padding: 6px 0;
}
.ab-link {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--link-color);
}
.ab-link-sm {
  font-size: var(--font-ui-smaller);
}
.ab-link:hover {
  color: var(--link-color-hover);
}
.ab-upd .emd-btn:active:not(:disabled) {
  transform: scale(0.96);
}
@media (hover: none) {
  .ab-upd .emd-btn:active {
    transform: none;
  }
}
</style>
