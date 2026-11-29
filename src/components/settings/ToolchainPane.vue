<template>
  <div class="tc-pane">
    <!-- 顶部卡片：IntelliJ IDEA 配置自动继承 -->
    <div class="tc-idea-card">
      <div class="tc-idea-head">
        <label class="tc-check">
          <input v-model="autoInheritIdea" type="checkbox" @change="persistAll" />
          <span class="tc-idea-title">自动继承当前项目 .idea 配置（项目级优先）</span>
        </label>
        <div class="tc-idea-ops">
          <button
            v-if="ideaCfg?.found"
            type="button"
            class="emd-btn emd-btn-sm emd-btn-accent"
            title="把当前项目探测到的 IDEA 配置填入下方全局默认值"
            @click="applyIdeaToGlobal"
          >
            <Icon name="download" :size="12" />
            <span>一键填入全局</span>
          </button>
          <button
            type="button"
            class="emd-btn emd-btn-sm"
            :disabled="loadingIdea"
            title="重新扫描工作区 .idea 与本机 JDK"
            @click="refreshEnv"
          >
            <Icon name="refresh-cw" :size="12" :class="{ 'is-spin': loadingIdea }" />
            <span>刷新</span>
          </button>
        </div>
      </div>

      <p class="tc-idea-note">
        开启后，打开含 <code>.idea</code> 的项目时自动沿用 IDEA 的 JDK、Maven 主目录、settings.xml、本地仓库与 VM 参数；关闭则强制使用下方全局设置。单条运行配置内的显式设置始终最高优先。
      </p>

      <div v-if="ideaCfg?.found" class="tc-idea-grid">
        <div v-if="ideaCfg.jdk_name || ideaCfg.jdk_home" class="tc-idea-item">
          <span class="tc-idea-k">IDEA JDK</span>
          <span class="tc-idea-v tc-mono" :title="ideaCfg.jdk_home || ideaCfg.jdk_name">
            {{ ideaCfg.jdk_name ? `${ideaCfg.jdk_name}${ideaCfg.jdk_home ? ` → ${ideaCfg.jdk_home}` : "（未匹配本机目录）"}` : ideaCfg.jdk_home }}
          </span>
        </div>
        <div v-if="ideaCfg.maven_home" class="tc-idea-item">
          <span class="tc-idea-k">Maven 目录</span>
          <span class="tc-idea-v tc-mono" :title="ideaCfg.maven_home">{{ ideaCfg.maven_home }}</span>
        </div>
        <div v-if="ideaCfg.settings_file" class="tc-idea-item">
          <span class="tc-idea-k">settings.xml</span>
          <span class="tc-idea-v tc-mono" :title="ideaCfg.settings_file">{{ ideaCfg.settings_file }}</span>
        </div>
        <div v-if="ideaCfg.local_repository" class="tc-idea-item">
          <span class="tc-idea-k">本地仓库</span>
          <span class="tc-idea-v tc-mono" :title="ideaCfg.local_repository">{{ ideaCfg.local_repository }}</span>
        </div>
        <div v-if="ideaCfg.vm_options" class="tc-idea-item">
          <span class="tc-idea-k">VM 参数</span>
          <span class="tc-idea-v tc-mono" :title="ideaCfg.vm_options">{{ ideaCfg.vm_options }}</span>
        </div>
      </div>
      <div v-else class="tc-idea-empty">
        当前工作区未检测到 .idea 项目配置，将使用下方全局设置与系统自动探测。
      </div>
    </div>

    <!-- 分组 1：JDK 与 JVM 内存 -->
    <div class="tc-sec">JDK 与 JVM 内存</div>

    <div class="st-row">
      <label>默认 JDK</label>
      <div class="tc-main">
        <select
          v-if="jdks.length"
          class="tc-select"
          :value="matchedJdkHome"
          @change="onPickJdk($event)"
        >
          <option value="">自动探测 / 跟随项目 .idea</option>
          <option v-for="j in jdks" :key="j.home" :value="j.home">
            {{ j.name }} — {{ j.home }}
          </option>
        </select>
        <div class="tc-input-line">
          <input
            v-model="jdkRow.path"
            type="text"
            class="tc-mono"
            placeholder="JDK 主目录或 java.exe（留空自动探测或继承 .idea）"
            @change="persistAll"
          />
          <button type="button" class="emd-btn tc-browse" title="选择 JDK 目录" @click="browseDir(jdkRow)">
            <Icon name="folder" :size="13" />
          </button>
          <button type="button" class="emd-btn tc-detect" @click="detect(jdkRow)">
            {{ t("tc.detect") }}
          </button>
        </div>
        <div class="tc-status">
          <template v-if="jdkRow.info">
            <Icon v-if="jdkRow.info.found" name="check" :size="12" class="tc-ok" />
            <Icon v-else name="alert-triangle" :size="12" class="tc-bad" />
            <span :class="jdkRow.info.found ? 'tc-ok' : 'tc-bad'">
              {{ jdkRow.info.found ? `${jdkRow.info.version || t("tc.found")} · ${jdkRow.info.path}` : jdkRow.info.error || t("tc.missing") }}
            </span>
          </template>
          <span v-else class="tc-hint">已扫描系统 PATH、JAVA_HOME、~/.jdks 与 IDEA jdk.table.xml</span>
        </div>
      </div>
    </div>

    <div class="st-row">
      <label>JVM 堆内存</label>
      <div class="tc-main">
        <div class="tc-mem-grid">
          <div class="tc-mem-box">
            <span class="tc-mem-tag">初始堆 -Xms</span>
            <input
              v-model="jvmXms"
              type="text"
              class="tc-mono"
              placeholder="如 512m"
              @change="persistAll"
            />
            <div class="tc-chips">
              <button
                v-for="p in xmsPresets"
                :key="p"
                type="button"
                class="tc-chip"
                :class="{ 'is-on': jvmXms.trim().toLowerCase() === p }"
                @click="toggleMem('xms', p)"
              >
                {{ p }}
              </button>
            </div>
          </div>
          <div class="tc-mem-box">
            <span class="tc-mem-tag">最大堆 -Xmx</span>
            <input
              v-model="jvmXmx"
              type="text"
              class="tc-mono"
              placeholder="如 2048m"
              @change="persistAll"
            />
            <div class="tc-chips">
              <button
                v-for="p in xmxPresets"
                :key="p"
                type="button"
                class="tc-chip"
                :class="{ 'is-on': jvmXmx.trim().toLowerCase() === p }"
                @click="toggleMem('xmx', p)"
              >
                {{ p }}
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>

    <div class="st-row">
      <label>附加 JVM 参数</label>
      <div class="tc-main">
        <input
          v-model="jvmOptions"
          type="text"
          class="tc-mono"
          placeholder="如 -Dfile.encoding=UTF-8 -XX:+UseG1GC（注入 MAVEN_OPTS 与运行配置）"
          @change="persistAll"
        />
        <div class="tc-chips">
          <button
            v-for="opt in vmPresets"
            :key="opt"
            type="button"
            class="tc-chip tc-mono"
            :class="{ 'is-on': hasVmToken(opt) }"
            @click="toggleVmToken(opt)"
          >
            {{ opt }}
          </button>
        </div>
      </div>
    </div>

    <!-- 分组 2：Maven 配置 -->
    <div class="tc-sec">Maven 构建配置</div>

    <div class="st-row">
      <label>Maven 目录</label>
      <div class="tc-main">
        <div class="tc-input-line">
          <input
            v-model="mavenRow.path"
            type="text"
            class="tc-mono"
            placeholder="Maven 安装根目录或 bin/mvn.cmd（留空自动探测或继承 .idea）"
            @change="persistAll"
          />
          <button type="button" class="emd-btn tc-browse" title="选择 Maven 目录" @click="browseDir(mavenRow)">
            <Icon name="folder" :size="13" />
          </button>
          <button type="button" class="emd-btn tc-detect" @click="detect(mavenRow)">
            {{ t("tc.detect") }}
          </button>
        </div>
        <div class="tc-status">
          <template v-if="mavenRow.info">
            <Icon v-if="mavenRow.info.found" name="check" :size="12" class="tc-ok" />
            <Icon v-else name="alert-triangle" :size="12" class="tc-bad" />
            <span :class="mavenRow.info.found ? 'tc-ok' : 'tc-bad'">
              {{ mavenRow.info.found ? `${mavenRow.info.version || t("tc.found")} · ${mavenRow.info.path}` : mavenRow.info.error || t("tc.missing") }}
            </span>
          </template>
          <span v-else class="tc-hint">{{ t("tc.hint") }}</span>
        </div>
      </div>
    </div>

    <div class="st-row">
      <label>settings.xml</label>
      <div class="tc-main">
        <div class="tc-input-line">
          <input
            v-model="mavenSettings"
            type="text"
            class="tc-mono"
            placeholder="留空自动继承 .idea 或 Maven 默认 settings.xml"
            @change="persistAll"
          />
          <button type="button" class="emd-btn tc-browse" title="选择 settings.xml 文件" @click="browseSettingsXml">
            <Icon name="folder" :size="13" />
          </button>
        </div>
      </div>
    </div>

    <div class="st-row">
      <label>本地仓库</label>
      <div class="tc-main">
        <div class="tc-input-line">
          <input
            v-model="mavenRepoLocal"
            type="text"
            class="tc-mono"
            placeholder="留空自动继承 .idea 或默认 ~/.m2/repository"
            @change="persistAll"
          />
          <button type="button" class="emd-btn tc-browse" title="选择本地仓库目录" @click="browseRepoDir">
            <Icon name="folder" :size="13" />
          </button>
        </div>
      </div>
    </div>

    <div class="st-row">
      <label>并行与开关</label>
      <div class="tc-main">
        <div class="tc-inline-opts">
          <span class="tc-sub-lbl">并行线程 (-T)</span>
          <select v-model="mavenThreads" class="tc-select tc-select-sm" @change="persistAll">
            <option value="">默认（单线程）</option>
            <option value="1C">1C（每核 1 线程）</option>
            <option value="2C">2C（每核 2 线程）</option>
            <option value="4">4 线程</option>
          </select>
          <label class="tc-check">
            <input v-model="mavenSkipTests" type="checkbox" @change="persistAll" />
            <span>构建跳过测试 (-DskipTests)</span>
          </label>
          <label class="tc-check">
            <input v-model="mavenOffline" type="checkbox" @change="persistAll" />
            <span>默认离线 (-o)</span>
          </label>
        </div>
      </div>
    </div>

    <!-- 分组 3：其他工具链 -->
    <div class="tc-sec">其他开发工具</div>

    <div class="st-row" v-for="row in otherRows" :key="row.kind">
      <label>{{ row.label }}</label>
      <div class="tc-main">
        <div class="tc-input-line">
          <input
            v-model="row.path"
            type="text"
            class="tc-mono"
            :placeholder="row.placeholder"
            @change="persistAll"
          />
          <button type="button" class="emd-btn tc-detect" :title="t('tc.detect')" @click="detect(row)">
            {{ t("tc.detect") }}
          </button>
        </div>
        <div class="tc-status">
          <template v-if="row.info">
            <Icon v-if="row.info.found" name="check" :size="12" class="tc-ok" />
            <Icon v-else name="alert-triangle" :size="12" class="tc-bad" />
            <span :class="row.info.found ? 'tc-ok' : 'tc-bad'">
              {{ row.info.found ? row.info.version || t("tc.found") : row.info.error || t("tc.missing") }}
            </span>
          </template>
          <span v-else class="tc-hint">{{ t("tc.hint") }}</span>
        </div>
      </div>
    </div>

    <div class="st-row tc-actions">
      <button type="button" class="emd-btn emd-btn-accent" :disabled="detecting" @click="detectAll">
        <Icon name="refresh-cw" :size="12" :class="{ 'is-spin': detecting }" />
        <span>{{ t("tc.detectAll") }}</span>
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import Icon from "../common/Icon.vue";
import { useSettingsStore } from "../../stores/settings";
import { useUiStore } from "../../stores/ui";
import { api } from "../../ipc/tauri";
import type { IdeaProjectConfig, JdkItem, ToolInfo } from "../../types";
import { t } from "../../i18n";

interface ToolRow {
  kind: string;
  label: string;
  get: () => string;
  set: (v: string) => void;
  placeholder: string;
  path: string;
  info: ToolInfo | null;
}

const settings = useSettingsStore();
const ui = useUiStore();
const detecting = ref(false);
const loadingIdea = ref(false);
const jdks = ref<JdkItem[]>([]);
const ideaCfg = ref<IdeaProjectConfig | null>(null);

const xmsPresets = ["256m", "512m", "1024m", "2048m"];
const xmxPresets = ["1024m", "2048m", "4096m", "8192m"];
const vmPresets = ["-Dfile.encoding=UTF-8", "-XX:+UseG1GC", "-XX:MetaspaceSize=256m"];

const autoInheritIdea = ref(settings.data.auto_inherit_idea ?? true);
const jvmXms = ref(settings.data.jvm_xms ?? "");
const jvmXmx = ref(settings.data.jvm_xmx ?? "");
const jvmOptions = ref(settings.data.jvm_options ?? "");
const mavenSettings = ref(settings.data.maven_settings ?? "");
const mavenRepoLocal = ref(settings.data.maven_repo_local ?? "");
const mavenThreads = ref(settings.data.maven_threads ?? "");
const mavenSkipTests = ref(settings.data.maven_skip_tests ?? false);
const mavenOffline = ref(settings.data.maven_offline ?? false);

const rows = reactive<ToolRow[]>([
  { kind: "jdk", label: "JDK", get: () => settings.data.jdk_path, set: (v) => (settings.data.jdk_path = v), placeholder: "", path: "", info: null },
  { kind: "maven", label: "Maven", get: () => settings.data.maven_path, set: (v) => (settings.data.maven_path = v), placeholder: "", path: "", info: null },
  { kind: "node", label: "Node", get: () => settings.data.node_path, set: (v) => (settings.data.node_path = v), placeholder: "node.exe 路径（留空自动探测）", path: "", info: null },
  { kind: "git", label: "Git", get: () => settings.data.git_path, set: (v) => (settings.data.git_path = v), placeholder: "git.exe 路径（留空自动探测）", path: "", info: null },
  { kind: "svn", label: "SVN", get: () => settings.data.svn_path, set: (v) => (settings.data.svn_path = v), placeholder: "svn.exe 路径（留空自动探测）", path: "", info: null },
  { kind: "jrebel", label: "JRebel", get: () => settings.data.jrebel_path, set: (v) => (settings.data.jrebel_path = v), placeholder: "jrebel64.dll / jrebel.jar（留空自动扫描 IDEA 插件目录）", path: "", info: null },
]);
for (const r of rows) r.path = r.get();

const jdkRow = rows[0];
const mavenRow = rows[1];
const otherRows = computed(() => rows.slice(2));

const matchedJdkHome = computed(() => {
  const cur = jdkRow.path.trim().replace(/\\/g, "/").toLowerCase();
  if (!cur) return "";
  const hit = jdks.value.find((j) => j.home.replace(/\\/g, "/").toLowerCase() === cur);
  return hit ? hit.home : "";
});

async function persistAll() {
  for (const r of rows) r.set(r.path.trim());
  settings.data.auto_inherit_idea = autoInheritIdea.value;
  settings.data.jvm_xms = jvmXms.value.trim();
  settings.data.jvm_xmx = jvmXmx.value.trim();
  settings.data.jvm_options = jvmOptions.value.trim();
  settings.data.maven_settings = mavenSettings.value.trim();
  settings.data.maven_repo_local = mavenRepoLocal.value.trim();
  settings.data.maven_threads = mavenThreads.value.trim();
  settings.data.maven_skip_tests = mavenSkipTests.value;
  settings.data.maven_offline = mavenOffline.value;
  await settings.persist();
}

function onPickJdk(e: Event) {
  jdkRow.path = (e.target as HTMLSelectElement).value;
  void persistAll();
}

function toggleMem(kind: "xms" | "xmx", val: string) {
  if (kind === "xms") {
    jvmXms.value = jvmXms.value.trim().toLowerCase() === val ? "" : val;
  } else {
    jvmXmx.value = jvmXmx.value.trim().toLowerCase() === val ? "" : val;
  }
  void persistAll();
}

function hasVmToken(tok: string): boolean {
  return jvmOptions.value.split(/\s+/).includes(tok);
}

function toggleVmToken(tok: string) {
  const list = jvmOptions.value.split(/\s+/).filter(Boolean);
  const idx = list.indexOf(tok);
  if (idx >= 0) list.splice(idx, 1);
  else list.push(tok);
  jvmOptions.value = list.join(" ");
  void persistAll();
}

async function pickPath(directory: boolean, title: string, defaultPath?: string): Promise<string | null> {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const res = await open({
      directory,
      title,
      defaultPath: defaultPath?.trim() || undefined,
      filters: directory ? undefined : [{ name: "XML", extensions: ["xml"] }],
    });
    return typeof res === "string" && res ? res : null;
  } catch {
    return null;
  }
}

async function browseDir(row: ToolRow) {
  const picked = await pickPath(true, `选择 ${row.label} 目录`, row.path);
  if (!picked) return;
  row.path = picked;
  await detect(row);
}

async function browseSettingsXml() {
  const picked = await pickPath(false, "选择 Maven settings.xml", mavenSettings.value);
  if (!picked) return;
  mavenSettings.value = picked;
  await persistAll();
}

async function browseRepoDir() {
  const picked = await pickPath(true, "选择 Maven 本地仓库目录", mavenRepoLocal.value);
  if (!picked) return;
  mavenRepoLocal.value = picked;
  await persistAll();
}

async function applyIdeaToGlobal() {
  const cfg = ideaCfg.value;
  if (!cfg?.found) return;
  let count = 0;
  if (cfg.jdk_home) {
    jdkRow.path = cfg.jdk_home;
    count++;
  }
  if (cfg.maven_home) {
    mavenRow.path = cfg.maven_home;
    count++;
  }
  if (cfg.settings_file) {
    mavenSettings.value = cfg.settings_file;
    count++;
  }
  if (cfg.local_repository) {
    mavenRepoLocal.value = cfg.local_repository;
    count++;
  }
  if (cfg.vm_options) {
    jvmOptions.value = cfg.vm_options;
    count++;
  }
  if (cfg.offline !== null) {
    mavenOffline.value = cfg.offline;
  }
  if (cfg.skip_tests !== null) {
    mavenSkipTests.value = cfg.skip_tests;
  }
  await persistAll();
  ui.notify(`已从 .idea 导入 ${count} 项工具链配置为全局默认`, "success");
}

async function detect(row: ToolRow) {
  await persistAll();
  row.info = await api.toolchainDetect(row.kind, row.path.trim() || null);
}

async function detectAll() {
  detecting.value = true;
  try {
    await persistAll();
    try { await api.toolchainRefresh(); } catch { /* 忽略：旧后端无此命令 */ }
    for (const row of rows) {
      row.info = await api.toolchainDetect(row.kind, row.path.trim() || null);
    }
    await refreshEnv();
  } finally {
    detecting.value = false;
  }
}

async function refreshEnv() {
  loadingIdea.value = true;
  try {
    const [cfg, list] = await Promise.all([
      invoke<IdeaProjectConfig>("idea_detect_project_config").catch(() => null),
      api.toolchainListJdks().catch(() => [] as JdkItem[]),
    ]);
    ideaCfg.value = cfg;
    jdks.value = list;
  } finally {
    loadingIdea.value = false;
  }
}

onMounted(() => {
  void refreshEnv();
});
</script>

<style scoped>
.tc-pane {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.tc-idea-card {
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  background: var(--background-primary);
  padding: 10px 12px;
  margin-bottom: 8px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.tc-idea-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex-wrap: wrap;
}
.tc-idea-title {
  font-weight: 600;
  color: var(--text-normal);
}
.tc-idea-ops {
  display: flex;
  align-items: center;
  gap: 6px;
}
.tc-idea-note {
  margin: 0;
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
  line-height: 1.5;
}
.tc-idea-note code {
  font-family: var(--font-mono);
  background: var(--code-background);
  padding: 1px 4px;
  border-radius: var(--radius-s);
}
.tc-idea-grid {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding-top: 4px;
  border-top: 1px solid var(--background-modifier-border);
}
.tc-idea-item {
  display: flex;
  align-items: baseline;
  gap: 8px;
  font-size: var(--font-ui-smaller);
}
.tc-idea-k {
  width: 78px;
  flex-shrink: 0;
  color: var(--text-muted);
}
.tc-idea-v {
  color: var(--text-normal);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  user-select: text;
}
.tc-idea-empty {
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
  padding-top: 2px;
}
.tc-sec {
  font-size: var(--font-ui-smaller);
  font-weight: 600;
  color: var(--text-muted);
  padding: 8px 0 4px;
  border-bottom: 1px solid var(--background-modifier-border);
}
.tc-pane .st-row {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 8px 0;
  border-bottom: 1px solid var(--background-modifier-border);
}
.tc-pane .st-row > label {
  width: 84px;
  flex-shrink: 0;
  color: var(--text-muted);
  padding-top: 5px;
}
.tc-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.tc-input-line {
  display: flex;
  align-items: center;
  gap: 6px;
}
.tc-input-line input {
  flex: 1;
  min-width: 0;
}
.tc-mono {
  font-family: var(--font-mono);
}
.tc-select {
  width: 100%;
  min-width: 0;
}
.tc-select-sm {
  width: auto;
  min-width: 128px;
}
.tc-browse {
  flex-shrink: 0;
  padding: 0 8px;
  transition: border-color var(--anim-hover), transform var(--anim-press);
}
.tc-browse:active {
  transform: scale(0.96);
}
.tc-detect {
  flex-shrink: 0;
}
.tc-mem-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}
.tc-mem-box {
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.tc-mem-tag {
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
}
.tc-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}
.tc-chip {
  height: 22px;
  padding: 0 7px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  transition: border-color var(--anim-hover), background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.tc-chip:hover {
  border-color: var(--background-modifier-border-hover);
  color: var(--text-normal);
}
.tc-chip.is-on {
  border-color: var(--interactive-accent);
  background: var(--interactive-accent-hover-alt);
  color: var(--text-normal);
}
.tc-chip:active {
  transform: scale(0.96);
}
@media (hover: none) {
  .tc-chip:active,
  .tc-browse:active {
    transform: none;
  }
}
.tc-inline-opts {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px;
}
.tc-sub-lbl {
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
}
.tc-check {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--text-normal);
  cursor: pointer;
}
.tc-status {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: var(--font-ui-smaller);
  min-height: 16px;
}
.tc-ok {
  color: var(--text-success);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tc-bad {
  color: var(--text-error);
}
.tc-hint {
  color: var(--text-faint);
}
.tc-actions {
  margin-top: 8px;
  border-bottom: none !important;
}
.is-spin {
  animation: tc-spin var(--anim-loop) linear infinite;
}
@keyframes tc-spin {
  to {
    transform: rotate(360deg);
  }
}
</style>
