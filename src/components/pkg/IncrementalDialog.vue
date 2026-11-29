<template>
  <transition name="emd-fade">
    <div v-if="ui.pkgOpen" class="emd-modal-bg" @click.self="ui.pkgOpen = false">
      <div class="emd-modal pk-modal">
        <!-- 标题与模式切换 -->
        <div class="pk-head">
          <div class="pk-title">
            <Icon name="archive" :size="15" />
            <span>{{ t("pk.title") }}</span>
          </div>
          <div class="pk-seg">
            <button
              class="pk-seg-btn"
              :class="{ 'is-active': ui.pkgTab === 'batch' }"
              @click="switchMode('batch')"
            >
              打包批次
              <span v-if="pkgBatch.activeCount > 0" class="pk-badge">{{ pkgBatch.activeCount }}</span>
            </button>
            <button
              class="pk-seg-btn"
              :class="{ 'is-active': ui.pkgTab === 'baseline' }"
              @click="switchMode('baseline')"
            >
              版本基线
            </button>
          </div>
          <button class="pk-close" title="关闭" @click="ui.pkgOpen = false">
            <Icon name="x" :size="14" />
          </button>
        </div>

        <!-- 模式 1：打包批次 -->
        <template v-if="ui.pkgTab === 'batch'">
          <div class="pk-batch-bar">
            <label class="pk-label">当前批次</label>
            <select
              v-if="pkgBatch.batches.length && !nameMode"
              :value="pkgBatch.active?.id ?? ''"
              class="pk-select"
              @change="onSelectBatch"
            >
              <option v-for="b in pkgBatch.batches" :key="b.id" :value="b.id">
                {{ b.name }}（{{ b.files.length }} 项）
              </option>
            </select>
            <div v-else-if="nameMode" class="pk-inline-edit">
              <input
                ref="nameInputRef"
                v-model="nameDraft"
                class="pk-input"
                :placeholder="nameMode === 'create' ? '输入新批次名称，如 2026-11 补丁' : '输入新的批次名称'"
                @keydown.enter.prevent="commitName"
                @keydown.esc.prevent="cancelName"
              />
              <button class="emd-btn emd-btn-accent pk-mini-btn" @click="commitName">确定</button>
              <button class="emd-btn pk-mini-btn" @click="cancelName">取消</button>
            </div>
            <div v-else class="pk-no-batch">尚未创建打包批次</div>

            <div v-if="!nameMode" class="pk-batch-ops">
              <button class="emd-btn pk-mini-btn" title="新建打包批次" @click="startCreate">
                <Icon name="plus" :size="12" />
                新建
              </button>
              <button
                v-if="pkgBatch.active"
                class="pk-icon-btn"
                title="重命名当前批次"
                @click="startRename"
              >
                <Icon name="pencil" :size="13" />
              </button>
              <button
                v-if="pkgBatch.active"
                class="pk-icon-btn pk-icon-danger"
                title="删除当前批次"
                @click="deleteActiveBatch"
              >
                <Icon name="trash-2" :size="13" />
              </button>
            </div>
          </div>

          <!-- 批次文件清单 -->
          <div class="pk-file-box">
            <div class="pk-file-head">
              <span>已选清单（{{ activeFiles.length }} 项）</span>
              <span v-if="pkgBatch.active" class="pk-file-time">
                更新于 {{ pkgBatch.active.updated }}
              </span>
              <button
                v-if="pkgBatch.active && activeFiles.length > 0"
                class="pk-link-btn"
                @click="clearActiveBatch"
              >
                清空
              </button>
            </div>

            <div v-if="activeFiles.length > 0" class="pk-file-list">
              <div v-for="p in activeFiles" :key="p" class="pk-file-item" :title="p">
                <Icon name="file-text" :size="12" class="pk-file-icon" />
                <span class="pk-file-path">{{ p }}</span>
                <button
                  class="pk-file-rm"
                  title="移出批次"
                  @click="removeFileFromBatch(p)"
                >
                  <Icon name="x" :size="11" />
                </button>
              </div>
            </div>
            <div v-else class="pk-empty">
              当前批次暂无文件。可在左侧「项目结构」或「版本控制」中右键单选/多选（Ctrl / Shift）文件或目录，选择「加入打包批次」。
            </div>
          </div>

          <div class="pk-row">
            <label>{{ t("pk.template") }}</label>
            <div class="pk-seg">
              <button
                v-for="tp in templates"
                :key="tp.key"
                class="pk-seg-btn"
                :class="{ 'is-active': template === tp.key }"
                @click="template = tp.key"
              >
                {{ tp.label }}
              </button>
            </div>
          </div>
          <div class="pk-tip">{{ templateTip }}</div>

          <label class="pk-check">
            <input v-model="includeRaw" type="checkbox" />
            <span>非 Java / 资源文件按相对路径直拷入包（如 .sql / .js / .jsp / .xml）</span>
          </label>

          <div class="pk-actions">
            <button
              class="emd-btn emd-btn-accent"
              :disabled="!activeFiles.length || building"
              @click="buildBatch"
            >
              <Icon name="archive" :size="13" />
              {{ building ? t("pk.building") : "按此批次生成增量包" }}
            </button>
          </div>
        </template>

        <!-- 模式 2：版本基线（原有能力完整保留） -->
        <template v-else>
          <div class="pk-row">
            <label>{{ t("pk.baseline") }}</label>
            <select v-model="baseline" class="pk-select">
              <option value="" disabled>{{ t("pk.pickBaseline") }}</option>
              <optgroup v-if="baselines.tags.length" :label="t('pk.tags')">
                <option v-for="tag in baselines.tags" :key="tag" :value="tag">{{ tag }}</option>
              </optgroup>
              <optgroup :label="t('pk.commits')">
                <option v-for="c in baselines.commits" :key="c.hash" :value="c.hash">
                  {{ c.hash }} {{ c.date }} {{ c.subject }}
                </option>
              </optgroup>
            </select>
          </div>

          <div class="pk-row">
            <label>{{ t("pk.template") }}</label>
            <div class="pk-seg">
              <button
                v-for="tp in templates"
                :key="tp.key"
                class="pk-seg-btn"
                :class="{ 'is-active': template === tp.key }"
                @click="template = tp.key"
              >
                {{ tp.label }}
              </button>
            </div>
          </div>
          <div class="pk-tip">{{ templateTip }}</div>

          <div class="pk-actions">
            <button
              class="emd-btn emd-btn-accent"
              :disabled="!baseline || building"
              @click="buildBaseline"
            >
              <Icon name="archive" :size="13" />
              {{ building ? t("pk.building") : t("pk.build") }}
            </button>
          </div>
        </template>

        <!-- 构建结果 -->
        <div v-if="result" class="pk-result">
          <div class="pk-result-head">
            <Icon name="check" :size="13" />
            <span class="pk-zip" :title="result.zip_path">{{ result.zip_path }}</span>
            <button class="emd-btn pk-mini-btn" title="在资源管理器中定位" @click="revealZip(result.zip_path)">
              <Icon name="folder-open" :size="12" />
              定位
            </button>
            <button class="emd-btn pk-mini-btn" @click="copyPath">{{ t("c.copy") }}</button>
          </div>
          <div class="pk-entries">
            <div v-for="e in result.entries.slice(0, 50)" :key="e" class="pk-entry">{{ e }}</div>
            <div v-if="result.entries.length > 50" class="pk-entry-more">
              … 其余 {{ result.entries.length - 50 }} 项
            </div>
          </div>
          <div v-if="result.skipped.length" class="pk-skipped">
            <div class="pk-skipped-title">{{ t("pk.skipped") }}（{{ result.skipped.length }}）</div>
            <div v-for="s in result.skipped.slice(0, 10)" :key="s" class="pk-entry">{{ s }}</div>
          </div>
        </div>
        <div v-if="buildError" class="pk-error">{{ buildError }}</div>

        <!-- 历史记录 -->
        <div v-if="recentHistory.length" class="pk-history">
          <div class="pk-history-title">{{ t("pk.history") }}</div>
          <div v-for="h in recentHistory" :key="h.time + h.zip" class="pk-history-item">
            <span class="pk-h-time">{{ h.time }}</span>
            <span v-if="h.vcs === 'batch'" class="pk-h-kind">批次</span>
            <span class="pk-h-base" :title="h.baseline">{{ h.baseline }}</span>
            <span class="pk-h-tpl">{{ h.template }}</span>
            <span class="pk-h-count">{{ h.count }} 项</span>
            <span class="pk-h-zip" :title="h.zip">{{ fileName(h.zip) }}</span>
            <button
              class="pk-h-reveal"
              title="在资源管理器中定位"
              @click="revealZip(h.zip)"
            >
              <Icon name="folder-open" :size="11" />
            </button>
          </div>
        </div>
      </div>
    </div>
  </transition>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import Icon from "../common/Icon.vue";
import { useUiStore } from "../../stores/ui";
import { useVaultStore } from "../../stores/vault";
import { usePkgBatchStore } from "../../stores/pkgBatch";
import { api } from "../../ipc/tauri";
import type { PkgBaselines, PkgHistoryItem, PkgResult } from "../../types";
import { t } from "../../i18n";

const ui = useUiStore();
const vault = useVaultStore();
const pkgBatch = usePkgBatchStore();

const baselines = ref<PkgBaselines>({ tags: [], commits: [] });
const history = ref<PkgHistoryItem[]>([]);
const baseline = ref("");
const template = ref("classes");
const includeRaw = ref(true);
const building = ref(false);
const result = ref<PkgResult | null>(null);
const buildError = ref("");

// 批次内联新建 / 重命名状态
const nameMode = ref<"" | "create" | "rename">("");
const nameDraft = ref("");
const nameInputRef = ref<HTMLInputElement | null>(null);

const activeFiles = computed(() => pkgBatch.active?.files ?? []);
const recentHistory = computed(() => [...history.value].reverse().slice(0, 8));

const templates = computed(() => [
  { key: "classes", label: t("pk.tplClasses") },
  { key: "war", label: t("pk.tplWar") },
  { key: "fatjar", label: t("pk.tplFatjar") },
]);

const templateTip = computed(() =>
  template.value === "war"
    ? t("pk.tipWar")
    : template.value === "fatjar"
      ? t("pk.tipFatjar")
      : t("pk.tipClasses"),
);

watch(
  () => ui.pkgOpen,
  async (open) => {
    if (!open) return;
    result.value = null;
    buildError.value = "";
    nameMode.value = "";
    try {
      const [b, h] = await Promise.all([
        api.pkgBaselines().catch(() => ({ tags: [], commits: [] })),
        api.pkgHistory().catch(() => []),
        pkgBatch.load(true),
      ]);
      baselines.value = b;
      history.value = h;
    } catch (e) {
      buildError.value = String(e);
    }
  },
  { immediate: true },
);

function switchMode(mode: "batch" | "baseline") {
  ui.pkgTab = mode;
  buildError.value = "";
}

function onSelectBatch(e: Event) {
  const id = (e.target as HTMLSelectElement).value;
  pkgBatch.select(id);
}

async function startCreate() {
  nameMode.value = "create";
  nameDraft.value = `批次 ${pkgBatch.batches.length + 1}`;
  await nextTick();
  nameInputRef.value?.focus();
  nameInputRef.value?.select();
}

async function startRename() {
  if (!pkgBatch.active) return;
  nameMode.value = "rename";
  nameDraft.value = pkgBatch.active.name;
  await nextTick();
  nameInputRef.value?.focus();
  nameInputRef.value?.select();
}

function cancelName() {
  nameMode.value = "";
  nameDraft.value = "";
}

async function commitName() {
  const name = nameDraft.value.trim();
  if (!name) {
    cancelName();
    return;
  }
  try {
    if (nameMode.value === "create") {
      await pkgBatch.createBatch(name);
    } else if (nameMode.value === "rename" && pkgBatch.active) {
      await pkgBatch.renameBatch(pkgBatch.active.id, name);
    }
  } catch (e) {
    buildError.value = String(e);
  } finally {
    cancelName();
  }
}

async function deleteActiveBatch() {
  if (!pkgBatch.active) return;
  const name = pkgBatch.active.name;
  await pkgBatch.deleteBatch(pkgBatch.active.id);
  ui.notify(`已删除批次「${name}」`, "info");
}

async function clearActiveBatch() {
  if (!pkgBatch.active) return;
  await pkgBatch.clearBatch(pkgBatch.active.id);
}

async function removeFileFromBatch(path: string) {
  if (!pkgBatch.active) return;
  await pkgBatch.removeFile(pkgBatch.active.id, path);
}

async function buildBatch() {
  if (!pkgBatch.active || !pkgBatch.active.files.length) return;
  building.value = true;
  buildError.value = "";
  result.value = null;
  try {
    result.value = await api.pkgBuildFiles(
      pkgBatch.active.files,
      template.value,
      pkgBatch.active.name,
      includeRaw.value,
    );
    history.value = await api.pkgHistory();
    ui.notify(`增量包已生成（${result.value.entries.length} 项）`, "success");
  } catch (e) {
    buildError.value = String(e);
  } finally {
    building.value = false;
  }
}

async function buildBaseline() {
  building.value = true;
  buildError.value = "";
  result.value = null;
  try {
    result.value = await api.pkgBuild(baseline.value, template.value);
    history.value = await api.pkgHistory();
    ui.notify(`增量包已生成（${result.value.entries.length} 项）`, "success");
  } catch (e) {
    buildError.value = String(e);
  } finally {
    building.value = false;
  }
}

async function copyPath() {
  if (!result.value) return;
  await navigator.clipboard.writeText(result.value.zip_path);
  ui.notify("已复制路径", "success");
}

async function revealZip(absPath: string) {
  const normAbs = absPath.replace(/\\/g, "/");
  const normRoot = vault.root.replace(/\\/g, "/").replace(/\/+$/, "");
  const rel =
    normRoot && normAbs.toLowerCase().startsWith(normRoot.toLowerCase() + "/")
      ? normAbs.slice(normRoot.length + 1)
      : fileName(absPath);
  try {
    await api.revealInExplorer(rel);
  } catch (e) {
    ui.notify(String(e), "error");
  }
}

function fileName(path: string): string {
  return path.replace(/\\/g, "/").split("/").pop() || path;
}

function onEsc(e: KeyboardEvent) {
  if (e.key !== "Escape" || !ui.pkgOpen) return;
  if (nameMode.value) {
    e.preventDefault();
    cancelName();
    return;
  }
  e.preventDefault();
  ui.pkgOpen = false;
}

onMounted(() => window.addEventListener("keydown", onEsc));
onUnmounted(() => window.removeEventListener("keydown", onEsc));
</script>

<style scoped>
.pk-modal {
  width: 620px;
  max-height: 82vh;
  overflow-y: auto;
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.pk-head {
  display: flex;
  align-items: center;
  gap: 10px;
}
.pk-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-weight: 700;
  font-size: var(--font-ui-medium);
  color: var(--text-normal);
  margin-right: auto;
}
.pk-close {
  width: 26px;
  height: 26px;
  border-radius: var(--radius-s);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.pk-close:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.pk-close:active {
  transform: scale(0.96);
}
.pk-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 16px;
  height: 15px;
  padding: 0 4px;
  margin-left: 4px;
  border-radius: 99px;
  background: var(--interactive-accent);
  color: var(--text-on-accent);
  font-size: 10px;
  font-weight: 600;
}
.pk-batch-bar {
  display: flex;
  align-items: center;
  gap: 8px;
}
.pk-label {
  width: 56px;
  flex-shrink: 0;
  color: var(--text-muted);
  font-size: var(--font-ui-size);
}
.pk-inline-edit {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 6px;
}
.pk-input {
  flex: 1;
  min-width: 0;
  height: 28px;
  padding: 0 8px;
  border-radius: var(--radius-s);
  border: 1px solid var(--interactive-accent);
  background: var(--background-primary);
  color: var(--text-normal);
  font-size: var(--font-ui-size);
}
.pk-no-batch {
  flex: 1;
  color: var(--text-faint);
  font-size: var(--font-ui-size);
}
.pk-batch-ops {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}
.pk-mini-btn {
  height: 26px;
  padding: 0 8px;
  font-size: var(--font-ui-smaller);
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.pk-mini-btn:active {
  transform: scale(0.96);
}
.pk-icon-btn {
  width: 26px;
  height: 26px;
  border-radius: var(--radius-s);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.pk-icon-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.pk-icon-danger:hover {
  color: var(--text-error);
}
.pk-icon-btn:active {
  transform: scale(0.96);
}
.pk-file-box {
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  background: var(--background-primary);
  overflow: hidden;
}
.pk-file-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 10px;
  border-bottom: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
}
.pk-file-time {
  margin-left: auto;
  color: var(--text-faint);
}
.pk-link-btn {
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  padding: 1px 4px;
  border-radius: var(--radius-s);
  transition: color var(--anim-hover), background var(--anim-hover), transform var(--anim-press);
}
.pk-link-btn:hover {
  color: var(--text-error);
  background: var(--background-modifier-hover);
}
.pk-link-btn:active {
  transform: scale(0.96);
}
.pk-file-list {
  max-height: 175px;
  overflow-y: auto;
  padding: 4px;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.pk-file-item {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 6px;
  border-radius: var(--radius-s);
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  color: var(--text-normal);
}
.pk-file-item:hover {
  background: var(--background-modifier-hover);
}
.pk-file-icon {
  flex-shrink: 0;
  color: var(--text-faint);
}
.pk-file-path {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.pk-file-rm {
  width: 18px;
  height: 18px;
  border-radius: var(--radius-s);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-faint);
  opacity: 0;
  flex-shrink: 0;
  transition: opacity var(--anim-hover), color var(--anim-hover), background var(--anim-hover), transform var(--anim-press);
}
.pk-file-item:hover .pk-file-rm,
.pk-file-rm:focus-visible {
  opacity: 1;
}
.pk-file-rm:hover {
  color: var(--text-error);
  background: var(--background-modifier-active-hover);
}
.pk-file-rm:active {
  transform: scale(0.96);
}
.pk-empty {
  padding: 18px 14px;
  text-align: center;
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  line-height: 1.55;
}
.pk-row {
  display: flex;
  align-items: center;
  gap: 10px;
}
.pk-row > label {
  width: 56px;
  flex-shrink: 0;
  color: var(--text-muted);
}
.pk-select {
  flex: 1;
  min-width: 0;
  height: 30px;
}
.pk-seg {
  display: flex;
  gap: 2px;
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  padding: 2px;
}
.pk-seg-btn {
  height: 24px;
  padding: 0 10px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  font-size: var(--font-ui-size);
  display: inline-flex;
  align-items: center;
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.pk-seg-btn:hover {
  color: var(--text-normal);
}
.pk-seg-btn.is-active {
  background: var(--background-modifier-active-hover);
  color: var(--text-normal);
}
.pk-seg-btn:active {
  transform: scale(0.96);
}
.pk-tip {
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  padding-left: 66px;
}
.pk-check {
  display: flex;
  align-items: center;
  gap: 6px;
  padding-left: 66px;
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  cursor: pointer;
  user-select: none;
}
.pk-actions {
  display: flex;
  justify-content: flex-end;
}
.pk-actions .emd-btn {
  transition: opacity var(--anim-hover), transform var(--anim-press);
}
.pk-actions .emd-btn:active {
  transform: scale(0.96);
}
.pk-result {
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  padding: 10px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.pk-result-head {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--text-success);
}
.pk-zip {
  flex: 1;
  min-width: 0;
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  direction: rtl;
  text-align: left;
}
.pk-entries {
  max-height: 140px;
  overflow-y: auto;
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
}
.pk-entry {
  color: var(--text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.pk-entry-more {
  color: var(--text-faint);
}
.pk-skipped-title {
  color: var(--text-warning);
  font-size: var(--font-ui-smaller);
}
.pk-skipped .pk-entry {
  color: var(--text-warning);
}
.pk-error {
  color: var(--text-error);
  font-size: var(--font-ui-smaller);
  white-space: pre-wrap;
}
.pk-history {
  border-top: 1px solid var(--background-modifier-border);
  padding-top: 8px;
}
.pk-history-title {
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  margin-bottom: 4px;
}
.pk-history-item {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: var(--font-ui-smaller);
  padding: 2px 4px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
}
.pk-history-item:hover {
  background: var(--background-modifier-hover);
}
.pk-h-time {
  flex-shrink: 0;
}
.pk-h-kind {
  flex-shrink: 0;
  padding: 0 5px;
  border-radius: var(--radius-s);
  background: var(--background-modifier-active-hover);
  color: var(--interactive-accent);
  font-size: 10px;
}
.pk-h-base {
  flex-shrink: 0;
  max-width: 110px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--font-mono);
}
.pk-h-tpl {
  flex-shrink: 0;
  font-family: var(--font-mono);
}
.pk-h-count {
  flex-shrink: 0;
}
.pk-h-zip {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.pk-h-reveal {
  width: 20px;
  height: 20px;
  border-radius: var(--radius-s);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-faint);
  flex-shrink: 0;
  transition: color var(--anim-hover), background var(--anim-hover), transform var(--anim-press);
}
.pk-h-reveal:hover {
  color: var(--text-normal);
  background: var(--background-modifier-active-hover);
}
.pk-h-reveal:active {
  transform: scale(0.96);
}
@media (hover: none) {
  .pk-close:active,
  .pk-mini-btn:active,
  .pk-icon-btn:active,
  .pk-link-btn:active,
  .pk-file-rm:active,
  .pk-seg-btn:active,
  .pk-actions .emd-btn:active,
  .pk-h-reveal:active {
    transform: none;
  }
}
</style>
