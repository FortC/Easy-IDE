<template>
  <div class="mv-panel">
    <!-- 顶部 IDEA 风格工具栏：刷新 / 自定义命令 / 全局开关 / 折叠 / 设置 -->
    <div class="mv-toolbar">
      <button
        class="mv-tbtn"
        :title="view === 'tree' ? '重新加载所有 Maven 项目 (Reload)' : '重新分析依赖树'"
        :disabled="loading || modLoading"
        @click="loadCurrent"
      >
        <Icon name="refresh-cw" :size="13" />
      </button>
      <button
        class="mv-tbtn"
        :class="{ 'is-on': goalBarOpen }"
        title="执行自定义 Maven 目标（如 clean install -T 1C）"
        @click="goalBarOpen = !goalBarOpen"
      >
        <Icon name="terminal" :size="13" />
      </button>

      <span class="mv-sep" />

      <button
        class="mv-flag-btn"
        :class="{ 'is-on': opts.skipTests }"
        title="跳过测试（执行命令自动附带 -DskipTests）"
        @click="toggleOpt('skipTests')"
      >
        <Icon name="zap" :size="11" />
        <span>跳测</span>
      </button>
      <button
        class="mv-flag-btn"
        :class="{ 'is-on': opts.offline }"
        title="离线模式（执行命令自动附带 -o）"
        @click="toggleOpt('offline')"
      >
        <Icon name="cloud" :size="11" />
        <span>离线</span>
      </button>
      <button
        class="mv-flag-btn"
        :class="{ 'is-on': opts.updateSnapshots }"
        title="强制更新快照依赖（执行命令自动附带 -U）"
        @click="toggleOpt('updateSnapshots')"
      >
        <Icon name="download" :size="11" />
        <span>-U</span>
      </button>

      <span class="mv-spacer" />

      <button
        v-if="view === 'tree'"
        class="mv-tbtn"
        title="全部折叠"
        @click="collapseAll"
      >
        <Icon name="minimize-2" :size="12" />
      </button>
      <button
        class="mv-tbtn"
        title="打开 Maven 工具链设置"
        @click="ui.openSettings('toolchain')"
      >
        <Icon name="settings" :size="13" />
      </button>
    </div>

    <!-- 视图切换：项目与命令（IDEA 主视图） | 依赖树（冲突排查） -->
    <div class="mv-viewtabs" role="tablist">
      <button
        class="mv-viewtab"
        :class="{ 'is-active': view === 'tree' }"
        role="tab"
        :aria-selected="view === 'tree'"
        @click="view = 'tree'"
      >
        项目与命令
        <span v-if="modTree.length" class="mv-tab-count">{{ modTree.length }}</span>
      </button>
      <button
        class="mv-viewtab"
        :class="{ 'is-active': view === 'deps' }"
        role="tab"
        :aria-selected="view === 'deps'"
        @click="switchToDeps"
      >
        {{ t("mv.viewDeps") }}
        <span v-if="conflictCount > 0" class="mv-conflict-badge">{{ conflictCount }}</span>
      </button>
      <span v-if="activeFlagSummary" class="mv-flag-summary" :title="'当前生效全局参数：' + activeFlagSummary">
        {{ activeFlagSummary }}
      </span>
    </div>

    <!-- 自定义 Maven 目标输入栏 -->
    <div v-if="goalBarOpen" class="mv-goal-bar">
      <div class="mv-goal-row">
        <select v-model="customModule" class="mv-goal-mod" title="目标模块">
          <option v-for="m in modTree" :key="m.rel_path" :value="m.rel_path">
            {{ `${"　".repeat(Math.min(m.depth, 3))}${m.artifact_id || m.rel_path}` }}
          </option>
          <option v-if="!modTree.length" value=".">根项目 (.)</option>
        </select>
        <input
          v-model="customGoal"
          type="text"
          class="mv-goal-in"
          placeholder="输入目标，如 clean install -T 1C"
          @keydown.enter="runCustomGoal"
        />
        <button
          class="mv-goal-run"
          :disabled="!customGoal.trim()"
          title="执行 Maven 目标"
          @click="runCustomGoal"
        >
          <Icon name="play" :size="11" />
        </button>
      </div>
      <div v-if="recentGoals.length" class="mv-recent">
        <button
          v-for="g in recentGoals"
          :key="g"
          class="mv-recent-chip"
          :title="'点击运行：mvn ' + g"
          @click="runQuickCustom(g)"
        >
          {{ g }}
        </button>
      </div>
    </div>

    <!-- 视图 A：IDEA 风格 Maven 项目树（配置文件 / 生命周期 / 常用命令 / 插件 / 依赖项） -->
    <template v-if="view === 'tree'">
      <div v-if="modTree.length > 2" class="mv-search-bar">
        <Icon name="search" :size="12" class="mv-search-ic" />
        <input
          v-model="modFilter"
          type="text"
          class="mv-search-in"
          placeholder="筛选模块名称或路径…"
        />
        <button v-if="modFilter" class="mv-clear-btn" title="清除筛选" @click="modFilter = ''">
          <Icon name="x" :size="11" />
        </button>
      </div>

      <div class="mv-scroll">
        <div v-if="modLoading" class="mv-empty">
          <span class="mv-dots"><i /><i /><i /></span>
          <span>{{ t("mv.modLoading") }}</span>
        </div>
        <div v-else-if="modTree.length === 0" class="mv-empty-box">
          <div>{{ t("mv.modEmpty") }}</div>
          <button class="emd-btn emd-btn-sm" @click="loadModTree">重新扫描 pom.xml</button>
        </div>

        <template v-else>
          <!-- 1. 配置文件（Profiles，对标 IDEA 顶部分组） -->
          <div v-if="allProfiles.length" class="mv-group">
            <button class="mv-node mv-node-root" @click="profilesOpen = !profilesOpen">
              <Icon :name="profilesOpen ? 'chevron-down' : 'chevron-right'" :size="12" class="mv-chev" />
              <Icon name="sliders" :size="12" class="mv-ic-muted" />
              <span class="mv-node-name">配置文件 (Profiles)</span>
              <span v-if="selectedProfiles.length" class="mv-badge is-accent">
                已选 {{ selectedProfiles.length }}
              </span>
            </button>
            <div v-if="profilesOpen" class="mv-children">
              <label
                v-for="p in allProfiles"
                :key="p"
                class="mv-profile-row"
                :title="'勾选后所有 Maven 命令自动附带 -P' + p"
              >
                <input
                  type="checkbox"
                  :checked="selectedProfiles.includes(p)"
                  @change="toggleProfile(p)"
                />
                <span class="mv-profile-name">{{ p }}</span>
              </label>
            </div>
          </div>

          <!-- 2. 递归 Maven 模块树（对标 IDEA：父 pom / 共享目录自动嵌套子模块） -->
          <MavenTreeNode
            v-for="node in filteredTree"
            :key="node.key"
            :node="node"
            :open-mods="openMods"
            :open-secs="openSecs"
            :open-plugins="openPlugins"
            :mod-deps-map="modDepsMap"
            :mod-deps-loading="modDepsLoading"
            :force-expand="!!modFilter.trim()"
            @toggle-mod="toggleMod"
            @toggle-sec="toggleSec"
            @toggle-plugin="togglePlugin"
            @toggle-deps="toggleModDeps"
            @exec-goal="execGoal"
            @open-pom="openPom"
            @show-mod-menu="showModMenu"
            @show-goal-menu="showGoalMenu"
            @inspect-deps="inspectModuleDepTree"
            @copy="copyText"
          />
        </template>
      </div>
    </template>

    <!-- 视图 B：完整依赖树（mvn dependency:tree，保留冲突标红 + 一键排除 + AI 分析） -->
    <template v-else>
      <div class="mv-filter">
        <select v-if="depModuleOptions.length > 0" v-model="selectedModule" class="mv-module-select" @change="loadDeps">
          <option value="">{{ t("mv.rootModule") }}</option>
          <option v-for="m in depModuleOptions" :key="m.path" :value="m.path">{{ m.name }}</option>
        </select>
        <input v-model="filter" type="text" class="mv-filter-input" :placeholder="t('mv.filterPh')" />
        <label class="mv-only-conflict">
          <input v-model="onlyConflict" type="checkbox" />
          {{ t("mv.onlyConflict") }}
        </label>
      </div>

      <div class="mv-tree">
        <div v-if="error" class="mv-error">{{ error }}</div>
        <div v-else-if="loading" class="mv-empty">
          <span class="mv-dots"><i /><i /><i /></span>
          <span>{{ t("mv.loading") }}</span>
        </div>
        <div v-else-if="flatNodes.length === 0" class="mv-empty-box">
          <div>{{ modules.length === 0 ? t("mv.empty") : t("mv.noMatch") }}</div>
          <button v-if="modules.length === 0" class="emd-btn emd-btn-sm" @click="loadDeps">
            运行 mvn dependency:tree
          </button>
        </div>
        <template v-else>
          <div v-for="node in flatNodes" :key="node.node.gav + node.idx" class="mv-row-wrap">
            <div
              class="emd-tree-item mv-row"
              :style="{ paddingLeft: 6 + node.node.depth * 12 + 'px' }"
              :title="node.node.gav"
              @contextmenu.prevent="showDepMenu($event, node)"
            >
              <span class="mv-art">{{ node.node.artifact }}</span>
              <span class="mv-ver" :class="{ 'is-conflict': node.node.conflict_with }">
                {{ node.node.version }}
              </span>
              <span v-if="node.node.scope" class="mv-scope">{{ node.node.scope }}</span>
              <span v-if="node.node.conflict_with" class="mv-conflict" :title="t('mv.conflictTip')">
                <Icon name="alert-triangle" :size="11" /> {{ node.node.conflict_with }}
              </span>
            </div>
          </div>
        </template>
      </div>
    </template>

    <!-- 右键菜单 -->
    <DropdownMenu
      :open="menu.visible"
      :x="menu.x"
      :y="menu.y"
      :items="menuItems"
      @select="onMenuSelect"
      @close="menu.visible = false"
    />
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import Icon from "../common/Icon.vue";
import DropdownMenu, { type DropItem } from "../common/DropdownMenu.vue";
import MavenTreeNode from "./MavenTreeNode.vue";
import { buildMavenTree, filterMavenTree } from "./mavenTree";
import { api } from "../../ipc/tauri";
import type { DepNode, ModuleTree, PomDep, PomModuleNode, ProjectModule } from "../../types";
import { useAgentStore } from "../../stores/agent";
import { useConsoleStore } from "../../stores/console";
import { useEditorStore } from "../../stores/editor";
import { useUiStore } from "../../stores/ui";
import { useVaultStore } from "../../stores/vault";
import { t, tf } from "../../i18n";

const OPTS_KEY = "easyide-maven-opts";
const RECENT_KEY = "easyide-maven-recent-goals";

const agent = useAgentStore();
const consoleStore = useConsoleStore();
const editor = useEditorStore();
const ui = useUiStore();
const vault = useVaultStore();

// ---- 全局 Maven 选项（对标 IDEA Skip Tests / Offline / Update Snapshots） ----
interface MavenOpts {
  skipTests: boolean;
  offline: boolean;
  updateSnapshots: boolean;
}

function loadOpts(): MavenOpts {
  try {
    const raw = JSON.parse(localStorage.getItem(OPTS_KEY) || "{}");
    return {
      skipTests: typeof raw.skipTests === "boolean" ? raw.skipTests : true,
      offline: typeof raw.offline === "boolean" ? raw.offline : false,
      updateSnapshots: typeof raw.updateSnapshots === "boolean" ? raw.updateSnapshots : false,
    };
  } catch {
    return { skipTests: true, offline: false, updateSnapshots: false };
  }
}

function loadRecent(): string[] {
  try {
    const raw = JSON.parse(localStorage.getItem(RECENT_KEY) || "[]");
    return Array.isArray(raw) ? raw.filter((x): x is string => typeof x === "string").slice(0, 8) : [];
  } catch {
    return [];
  }
}

const opts = reactive<MavenOpts>(loadOpts());
const recentGoals = ref<string[]>(loadRecent());

function toggleOpt(key: keyof MavenOpts) {
  opts[key] = !opts[key];
  try {
    localStorage.setItem(OPTS_KEY, JSON.stringify(opts));
  } catch {
    /* 忽略配额异常 */
  }
}

function pushRecentGoal(goal: string) {
  const clean = goal.trim();
  if (!clean) return;
  recentGoals.value = [clean, ...recentGoals.value.filter((x) => x !== clean)].slice(0, 8);
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(recentGoals.value));
  } catch {
    /* 忽略 */
  }
}

// ---- 双视图：默认进入 IDEA 风格「项目与命令」，秒开无需等待 mvn ----
type View = "tree" | "deps";
const view = ref<View>("tree");

const modTree = ref<PomModuleNode[]>([]);
const modLoading = ref(false);
const modFilter = ref("");
const goalBarOpen = ref(false);
const customModule = ref(".");
const customGoal = ref("clean install");

// 展开状态
const profilesOpen = ref(false);
const selectedProfiles = ref<string[]>([]);
const openMods = ref<Set<string>>(new Set());
const openSecs = ref<Set<string>>(new Set());
const openPlugins = ref<Set<string>>(new Set());

// 每个模块懒加载的 pom 依赖明细
const modDepsMap = reactive<Record<string, PomDep[]>>({});
const modDepsLoading = reactive<Record<string, boolean>>({});

// 依赖树视图状态
const modules = ref<ModuleTree[]>([]);
const loading = ref(false);
const error = ref("");
const filter = ref("");
const onlyConflict = ref(false);
const projectModules = ref<ProjectModule[]>([]);
const selectedModule = ref("");
const depsLoadedOnce = ref(false);

// ---- Profiles 聚合 ----
const allProfiles = computed<string[]>(() => {
  const set = new Set<string>();
  for (const m of modTree.value) {
    for (const p of m.profiles ?? []) set.add(p);
  }
  return [...set].sort();
});

function toggleProfile(p: string) {
  if (selectedProfiles.value.includes(p)) {
    selectedProfiles.value = selectedProfiles.value.filter((x) => x !== p);
  } else {
    selectedProfiles.value = [...selectedProfiles.value, p];
  }
}

const activeFlagSummary = computed(() => {
  const parts: string[] = [];
  if (opts.skipTests) parts.push("-DskipTests");
  if (opts.offline) parts.push("-o");
  if (opts.updateSnapshots) parts.push("-U");
  if (selectedProfiles.value.length) parts.push(`-P${selectedProfiles.value.join(",")}`);
  return parts.join(" ");
});

const moduleTree = computed(() => buildMavenTree(modTree.value));
const filteredTree = computed(() => filterMavenTree(moduleTree.value, modFilter.value));

const depModuleOptions = computed(() => {
  if (projectModules.value.length) return projectModules.value;
  return modTree.value
    .filter((m) => m.rel_path !== ".")
    .map((m) => ({ name: m.artifact_id || m.rel_path, path: m.rel_path, kind: "maven", entry: "", port: 0 }));
});

// ---- 树节点展开控制 ----
function toggleMod(key: string) {
  const next = new Set(openMods.value);
  if (next.has(key)) {
    next.delete(key);
  } else {
    next.add(key);
    // 叶子模块首次展开默认打开「生命周期」；父模块/目录分组优先展示清晰层级与子模块
    if (!key.startsWith("dir:")) {
      const hasChildren = modTree.value.some((m) => m.parent === key);
      if (!hasChildren && ![...openSecs.value].some((k) => k.startsWith(`${key}::`))) {
        const sNext = new Set(openSecs.value);
        sNext.add(`${key}::lifecycle`);
        openSecs.value = sNext;
      }
    }
  }
  openMods.value = next;
}

function isSecOpen(rel: string, sec: string): boolean {
  return openSecs.value.has(`${rel}::${sec}`);
}

function toggleSec(rel: string, sec: string) {
  const key = `${rel}::${sec}`;
  const next = new Set(openSecs.value);
  if (next.has(key)) next.delete(key);
  else next.add(key);
  openSecs.value = next;
}

function togglePlugin(rel: string, plKey: string) {
  const key = `${rel}::${plKey}`;
  const next = new Set(openPlugins.value);
  if (next.has(key)) next.delete(key);
  else next.add(key);
  openPlugins.value = next;
}

function collapseAll() {
  profilesOpen.value = false;
  openMods.value = new Set();
  openSecs.value = new Set();
  openPlugins.value = new Set();
}

async function toggleModDeps(m: PomModuleNode) {
  const opening = !isSecOpen(m.rel_path, "deps");
  toggleSec(m.rel_path, "deps");
  if (!opening || modDepsMap[m.rel_path]) return;
  modDepsLoading[m.rel_path] = true;
  try {
    modDepsMap[m.rel_path] = await api.mavenModuleDeps(m.rel_path === "." ? null : m.rel_path);
  } catch (e) {
    modDepsMap[m.rel_path] = [];
    ui.notify(`读取依赖失败：${e}`, "error");
  } finally {
    modDepsLoading[m.rel_path] = false;
  }
}

// ---- 命令拼接与执行（走 buildGoalRun，无 Windows 引号转义问题，直连底部控制台） ----
function buildFullGoal(baseGoal: string): string {
  const tokens = baseGoal.trim().split(/\s+/).filter(Boolean);
  const hasFlag = (prefix: string) => tokens.some((tk) => tk === prefix || tk.startsWith(prefix + "="));
  // 显式跑 test / surefire:test 时不强塞 -DskipTests
  const isExplicitTest = tokens.includes("test") || tokens.some((tk) => tk.includes("surefire:test"));
  if (opts.skipTests && !isExplicitTest && !hasFlag("-DskipTests") && !hasFlag("-Dmaven.test.skip")) {
    tokens.push("-DskipTests");
  }
  if (opts.offline && !tokens.includes("-o") && !tokens.includes("--offline")) {
    tokens.push("-o");
  }
  if (opts.updateSnapshots && !tokens.includes("-U") && !tokens.includes("--update-snapshots")) {
    tokens.push("-U");
  }
  if (selectedProfiles.value.length && !tokens.some((tk) => tk.startsWith("-P"))) {
    tokens.push(`-P${selectedProfiles.value.join(",")}`);
  }
  return tokens.join(" ");
}

async function execGoal(m: PomModuleNode, baseGoal: string, background = false, readyPattern?: string) {
  const fullGoal = buildFullGoal(baseGoal);
  const dir = m.rel_path === "." ? "" : m.rel_path;
  const label = `Maven ${m.artifact_id || m.rel_path}: ${baseGoal}`;
  try {
    const res = await api.buildGoalRun({
      kind: "maven",
      dir,
      goal: fullGoal,
      custom: true,
    });
    consoleStore.trackSpawned(res.id, res.command, {
      pid: res.pid,
      label,
      background,
      readyPattern,
    });
    ui.consoleTab = "output";
    ui.consoleVisible = true;
    ui.notify(`已启动：${label}`, "info");
  } catch (e) {
    ui.notify(String(e), "error");
  }
}

function runCustomGoal() {
  const goal = customGoal.value.trim();
  if (!goal) return;
  const target =
    modTree.value.find((m) => m.rel_path === customModule.value) ??
    modTree.value[0] ??
    ({ rel_path: ".", artifact_id: "root" } as PomModuleNode);
  pushRecentGoal(goal);
  const isBg = /(?:spring-boot|tomcat7?|jetty):run\b/.test(goal);
  void execGoal(target, goal, isBg);
}

function runQuickCustom(goal: string) {
  customGoal.value = goal;
  runCustomGoal();
}

function runInTerminal(m: PomModuleNode, baseGoal?: string) {
  const fullGoal = baseGoal ? buildFullGoal(baseGoal) : "";
  const dir = m.rel_path === "." ? "" : m.rel_path;
  const cmd = dir
    ? fullGoal
      ? `mvn -f ${dir}/pom.xml ${fullGoal}`
      : `cd ${dir}`
    : fullGoal
      ? `mvn ${fullGoal}`
      : "mvn -v";
  window.dispatchEvent(new CustomEvent("emd-terminal-run", { detail: cmd }));
  ui.consoleTab = "terminal";
  ui.consoleVisible = true;
}

function openPom(m: PomModuleNode) {
  const pomPath = m.rel_path === "." ? "pom.xml" : `${m.rel_path}/pom.xml`;
  void editor.openNote(pomPath);
}

function copyText(text: string) {
  void navigator.clipboard.writeText(text);
  ui.notify(`已复制：${text}`, "success");
}

function inspectModuleDepTree(m: PomModuleNode) {
  selectedModule.value = m.rel_path === "." ? "" : m.rel_path;
  view.value = "deps";
  void loadDeps();
}

// ---- 数据加载 ----
async function loadModTree() {
  modLoading.value = true;
  try {
    const list = await api.mavenModuleTree();
    modTree.value = list;
    // 清空过期模块依赖缓存
    for (const k of Object.keys(modDepsMap)) delete modDepsMap[k];
    if (list.length) {
      if (!list.some((m) => m.rel_path === customModule.value)) {
        customModule.value = list[0].rel_path;
      }
      // 首次打开：自动展开含子模块的父节点 / 目录分组，让左侧父子层次立即可见；全平级时展开前两个模块
      if (openMods.value.size === 0) {
        const treeRoots = moduleTree.value;
        const parents = treeRoots.filter((n) => n.children.length > 0);
        const mSet = new Set<string>();
        const sSet = new Set<string>();
        if (parents.length > 0) {
          for (const p of parents) {
            mSet.add(p.key);
          }
        } else {
          for (const r of treeRoots.slice(0, 2)) {
            mSet.add(r.key);
            if (r.module) sSet.add(`${r.module.rel_path}::lifecycle`);
          }
        }
        openMods.value = mSet;
        openSecs.value = sSet;
      }
    }
  } catch (e) {
    modTree.value = [];
    ui.notify(String(e), "error");
  } finally {
    modLoading.value = false;
  }
}

interface FlatNode {
  node: DepNode;
  parents: DepNode[];
  idx: number;
}

const flatNodes = computed<FlatNode[]>(() => {
  const out: FlatNode[] = [];
  const q = filter.value.trim().toLowerCase();
  let idx = 0;
  for (const m of modules.value) {
    walk(m.root, []);
  }
  function walk(node: DepNode, parents: DepNode[]) {
    const hit =
      (!q || node.gav.toLowerCase().includes(q)) &&
      (!onlyConflict.value || node.conflict_with);
    if (hit && node.depth > 0) {
      out.push({ node, parents: [...parents], idx: idx++ });
    }
    const next = [...parents, node];
    for (const c of node.children) walk(c, node.depth === 0 ? [] : next);
  }
  return out.slice(0, 500);
});

const conflictCount = computed(() => countConflicts(modules.value.map((m) => m.root)));

function countConflicts(nodes: DepNode[]): number {
  let n = 0;
  const walkAll = (node: DepNode) => {
    if (node.conflict_with) n++;
    node.children.forEach(walkAll);
  };
  nodes.forEach(walkAll);
  return n;
}

async function loadDeps() {
  loading.value = true;
  error.value = "";
  depsLoadedOnce.value = true;
  try {
    modules.value = await api.mavenDepTree(selectedModule.value || null);
  } catch (e) {
    error.value = String(e);
    modules.value = [];
  } finally {
    loading.value = false;
  }
}

function switchToDeps() {
  view.value = "deps";
  if (!depsLoadedOnce.value && !loading.value) {
    void loadDeps();
  }
}

function loadCurrent() {
  return view.value === "tree" ? loadModTree() : loadDeps();
}

// ---- 右键菜单（模块 / 单个 Goal / 依赖树节点） ----
const menu = reactive({
  visible: false,
  x: 0,
  y: 0,
  depTarget: null as FlatNode | null,
  modTarget: null as PomModuleNode | null,
  goalTarget: null as { mod: PomModuleNode; goal: string } | null,
});

function showDepMenu(ev: MouseEvent, node: FlatNode) {
  menu.x = ev.clientX;
  menu.y = ev.clientY;
  menu.depTarget = node;
  menu.modTarget = null;
  menu.goalTarget = null;
  menu.visible = true;
}

function showModMenu(ev: MouseEvent, m: PomModuleNode) {
  menu.x = ev.clientX;
  menu.y = ev.clientY;
  menu.depTarget = null;
  menu.modTarget = m;
  menu.goalTarget = null;
  menu.visible = true;
}

function showGoalMenu(ev: MouseEvent, mod: PomModuleNode, goal: string) {
  menu.x = ev.clientX;
  menu.y = ev.clientY;
  menu.depTarget = null;
  menu.modTarget = null;
  menu.goalTarget = { mod, goal };
  menu.visible = true;
}

const menuItems = computed<DropItem[]>(() => {
  if (menu.goalTarget) {
    return [
      { key: "goal-run", label: `在输出控制台运行：${menu.goalTarget.goal}`, icon: "play" },
      { key: "goal-term", label: "在集成终端中执行", icon: "terminal" },
      { key: "goal-fill", label: "填入自定义命令栏编辑", icon: "pencil" },
      { key: "goal-copy", label: "复制完整 mvn 命令", icon: "copy" },
    ];
  }
  if (menu.modTarget) {
    const m = menu.modTarget;
    const items: DropItem[] = [
      { key: "mod-install", label: "执行 clean install", icon: "download" },
      { key: "mod-package", label: "执行 clean package", icon: "package" },
      { key: "mod-compile", label: "执行 clean compile", icon: "hammer" },
      { key: "sep-1", label: "", separator: true },
      { key: "mod-pom", label: "打开 pom.xml", icon: "file-code" },
      { key: "mod-deptree", label: "查看模块依赖树（分析冲突）", icon: "layers" },
      { key: "mod-term", label: "在集成终端打开目录", icon: "terminal" },
    ];
    if (m.is_boot_app) {
      items.unshift({ key: "mod-boot", label: "启动 Spring Boot (spring-boot:run)", icon: "rocket" });
    } else if (m.has_tomcat || m.packaging === "war") {
      items.unshift({ key: "mod-tomcat", label: "启动 Tomcat (tomcat7:run)", icon: "rocket" });
    }
    return items;
  }
  return [
    { key: "copy", label: t("mv.copyGav"), icon: "copy" },
    { key: "exclude", label: t("mv.exclude"), icon: "x" },
    { key: "ai", label: t("mv.aiAnalyze"), icon: "zap" },
  ];
});

async function onMenuSelect(key: string) {
  menu.visible = false;
  if (menu.goalTarget) {
    const { mod, goal } = menu.goalTarget;
    if (key === "goal-run") {
      void execGoal(mod, goal);
    } else if (key === "goal-term") {
      runInTerminal(mod, goal);
    } else if (key === "goal-fill") {
      customModule.value = mod.rel_path;
      customGoal.value = buildFullGoal(goal);
      goalBarOpen.value = true;
    } else if (key === "goal-copy") {
      const f = mod.rel_path === "." ? "" : `-f ${mod.rel_path}/pom.xml `;
      copyText(`mvn ${f}${buildFullGoal(goal)}`);
    }
    return;
  }
  if (menu.modTarget) {
    const mod = menu.modTarget;
    if (key === "mod-boot") {
      void execGoal(mod, "spring-boot:run", true, "Started\\s+\\S+\\s+in\\s+[0-9.]+\\s+seconds");
    } else if (key === "mod-tomcat") {
      void execGoal(mod, "tomcat7:run", true, "Starting ProtocolHandler|Server startup in");
    } else if (key === "mod-install") {
      void execGoal(mod, "clean install");
    } else if (key === "mod-package") {
      void execGoal(mod, "clean package");
    } else if (key === "mod-compile") {
      void execGoal(mod, "clean compile");
    } else if (key === "mod-pom") {
      openPom(mod);
    } else if (key === "mod-deptree") {
      inspectModuleDepTree(mod);
    } else if (key === "mod-term") {
      runInTerminal(mod);
    }
    return;
  }
  const target = menu.depTarget;
  if (!target) return;
  if (key === "copy") {
    copyText(target.node.gav);
  } else if (key === "exclude") {
    await applyExclusion(target);
  } else if (key === "ai") {
    agent.openPanel();
    void agent.run(
      `Maven 依赖出现版本冲突，请分析并给出处理建议。冲突依赖：${target.node.gav} 被版本 ${target.node.conflict_with} 挤出；它的引入链：${chainText(target)}。可以用 read_file 查看 pom.xml 后，给出应该在哪依赖上加什么 exclusion，并说明理由。`,
    );
  }
}

function chainText(target: FlatNode): string {
  const names = [...target.parents.filter((p) => p.depth > 0).map((p) => p.gav), target.node.gav];
  return names.join(" → ");
}

async function applyExclusion(target: FlatNode) {
  const direct = [...target.parents].reverse().find((p) => p.depth === 1);
  if (!direct) {
    ui.notify(t("mv.noDirectDep"), "info");
    return;
  }
  const excl =
    target.parents.length > 1 ? target.parents[target.parents.length - 1] : target.node;
  const ok = await ui.confirm(
    tf("mv.confirmExclude", {
      dep: `${direct.group}:${direct.artifact}`,
      excl: `${excl.group}:${excl.artifact}`,
    }),
    { title: "排除传递依赖" },
  );
  if (!ok) return;
  try {
    await api.mavenApplyExclusion(
      direct.group,
      direct.artifact,
      excl.group,
      excl.artifact,
      selectedModule.value || null,
    );
    ui.notify(t("mv.excludeDone"), "success");
  } catch (e) {
    ui.notify(String(e), "error");
  }
}

async function initPanel() {
  try {
    const model = await api.projectDetect();
    projectModules.value = model.modules.filter(
      (m) => !m.kind || m.kind === "maven" || m.kind === "maven-spring-boot",
    );
  } catch {
    projectModules.value = [];
  }
  await loadModTree();
}

watch(
  () => vault.root,
  () => {
    openMods.value = new Set();
    openSecs.value = new Set();
    openPlugins.value = new Set();
    modules.value = [];
    depsLoadedOnce.value = false;
    void initPanel();
  },
);

onMounted(() => {
  void initPanel();
});
</script>

<style scoped>
.mv-panel {
  height: 100%;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  font-size: var(--font-ui-size);
}

/* 顶部 IDEA 工具栏 */
.mv-toolbar {
  display: flex;
  align-items: center;
  gap: 3px;
  padding: 5px 6px;
  border-bottom: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
  flex-shrink: 0;
}
.mv-tbtn {
  width: 26px;
  height: 26px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.mv-tbtn:hover:not(:disabled) {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.mv-tbtn.is-on {
  background: var(--background-modifier-active-hover);
  color: var(--interactive-accent);
}
.mv-tbtn:disabled {
  opacity: 0.45;
}
.mv-sep {
  width: 1px;
  height: 14px;
  background: var(--background-modifier-border);
  margin: 0 2px;
}
.mv-spacer {
  flex: 1;
}
.mv-flag-btn {
  height: 24px;
  padding: 0 7px;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  transition: background var(--anim-hover), color var(--anim-hover), border-color var(--anim-hover), transform var(--anim-press);
}
.mv-flag-btn:hover {
  color: var(--text-normal);
  border-color: var(--background-modifier-border-hover);
}
.mv-flag-btn.is-on {
  border-color: var(--interactive-accent);
  color: var(--interactive-accent);
  background: var(--background-modifier-active-hover);
  font-weight: 600;
}

/* 视图页签 */
.mv-viewtabs {
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 0 6px;
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.mv-viewtab {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 6px 9px;
  border-bottom: 2px solid transparent;
  color: var(--text-muted);
  font-size: var(--font-ui-size);
  white-space: nowrap;
  transition: color var(--anim-hover), border-color var(--anim-hover), transform var(--anim-press);
}
.mv-viewtab:hover {
  color: var(--text-normal);
}
.mv-viewtab.is-active {
  color: var(--text-normal);
  border-bottom-color: var(--interactive-accent);
  font-weight: 600;
}
.mv-tab-count {
  font-size: 10px;
  color: var(--text-faint);
}
.mv-conflict-badge {
  font-size: 10px;
  padding: 0 5px;
  border-radius: 8px;
  background: var(--text-error);
  color: var(--text-on-accent);
}
.mv-flag-summary {
  margin-left: auto;
  font-family: var(--font-mono);
  font-size: 10px;
  color: var(--text-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 120px;
}

/* 自定义命令输入栏 */
.mv-goal-bar {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 6px;
  border-bottom: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  flex-shrink: 0;
}
.mv-goal-row {
  display: flex;
  gap: 4px;
  align-items: center;
}
.mv-goal-mod {
  max-width: 108px;
  height: 28px;
  font-size: var(--font-ui-smaller);
  padding: 0 5px;
}
.mv-goal-in {
  flex: 1;
  min-width: 0;
  height: 28px;
  font-size: var(--font-ui-smaller);
  font-family: var(--font-mono);
  padding: 0 7px;
}
.mv-goal-run {
  width: 28px;
  height: 28px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  background: var(--interactive-accent);
  color: var(--text-on-accent);
  transition: opacity var(--anim-hover), transform var(--anim-press);
}
.mv-goal-run:disabled {
  opacity: 0.4;
}
.mv-recent {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}
.mv-recent-chip {
  height: 23px;
  padding: 0 7px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
  color: var(--text-muted);
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.mv-recent-chip:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}

/* 模块筛选 */
.mv-search-bar {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 4px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.mv-search-ic {
  color: var(--text-faint);
  flex-shrink: 0;
}
.mv-search-in {
  flex: 1;
  min-width: 0;
  height: 22px;
  border: none;
  background: transparent;
  padding: 0 2px;
  font-size: var(--font-ui-smaller);
}
.mv-search-in:focus {
  outline: none;
}
.mv-clear-btn {
  width: 18px;
  height: 18px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-faint);
}
.mv-clear-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}

/* 主树滚动区 */
.mv-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 4px 0 12px;
}
.mv-group {
  border-bottom: 1px solid var(--background-modifier-border);
  padding-bottom: 4px;
  margin-bottom: 4px;
}
.mv-node {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 4px 8px;
  text-align: left;
  color: var(--text-normal);
  border-radius: var(--radius-s);
  cursor: pointer;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.mv-node:hover {
  background: var(--background-modifier-hover);
}
.mv-chev {
  color: var(--text-faint);
  flex-shrink: 0;
}
.mv-ic-muted {
  color: var(--text-muted);
  flex-shrink: 0;
}
.mv-ic-accent {
  color: var(--interactive-accent);
  flex-shrink: 0;
}
.mv-node-name {
  font-size: var(--font-ui-smaller);
  font-weight: 600;
}
.mv-badge {
  margin-left: auto;
  font-size: 10px;
  padding: 0 5px;
  border-radius: var(--radius-s);
  background: var(--background-modifier-hover);
  color: var(--text-muted);
}
.mv-badge.is-accent {
  color: var(--interactive-accent);
}

/* Profiles */
.mv-children {
  padding: 2px 8px 2px 24px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.mv-profile-row {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 2px 4px;
  border-radius: var(--radius-s);
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  cursor: pointer;
}
.mv-profile-row:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.mv-profile-name {
  font-family: var(--font-mono);
}

/* 依赖树视图 */
.mv-filter {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  padding: 6px 8px;
  align-items: center;
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.mv-module-select {
  width: 100%;
  height: 24px;
  font-size: var(--font-ui-smaller);
}
.mv-filter-input {
  flex: 1;
  min-width: 0;
  height: 24px;
  font-size: var(--font-ui-smaller);
}
.mv-only-conflict {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  white-space: nowrap;
  cursor: pointer;
}
.mv-tree {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 4px;
}
.mv-row {
  font-size: var(--font-ui-smaller);
  gap: 6px;
}
.mv-art {
  color: var(--text-normal);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mv-ver {
  font-family: var(--font-mono);
  color: var(--text-muted);
  flex-shrink: 0;
}
.mv-ver.is-conflict {
  color: var(--text-error);
  text-decoration: line-through;
}
.mv-scope {
  font-size: 10px;
  color: var(--text-faint);
  padding: 0 4px;
  border: 1px solid var(--background-modifier-border);
  border-radius: 3px;
  flex-shrink: 0;
}
.mv-conflict {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  color: var(--text-error);
  font-size: 10px;
  flex-shrink: 0;
}
.mv-error {
  color: var(--text-error);
  padding: 12px;
  font-size: var(--font-ui-smaller);
  white-space: pre-wrap;
}
.mv-empty {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  color: var(--text-faint);
  padding: 24px 8px;
  font-size: var(--font-ui-smaller);
}
.mv-empty-box {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  color: var(--text-faint);
  padding: 28px 12px;
  text-align: center;
  font-size: var(--font-ui-smaller);
}

/* 三点脉冲（遵守动效红线，禁止旋转 spinner） */
.mv-dots {
  display: inline-flex;
  gap: 3px;
  align-items: center;
}
.mv-dots i {
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background: var(--text-faint);
  animation: mv-pulse var(--anim-loop) infinite;
}
.mv-dots i:nth-child(2) {
  animation-delay: 0.16s;
}
.mv-dots i:nth-child(3) {
  animation-delay: 0.32s;
}
@keyframes mv-pulse {
  0%,
  60%,
  100% {
    opacity: 0.3;
    transform: translateY(0);
  }
  30% {
    opacity: 1;
    transform: translateY(-2px);
  }
}
@media (prefers-reduced-motion: reduce) {
  .mv-dots i {
    animation: none;
    opacity: 0.6;
  }
}

/* 高频按钮按压反馈（scoped 组件显式声明 + 触摸端禁用） */
.mv-tbtn:active:not(:disabled),
.mv-flag-btn:active,
.mv-viewtab:active,
.mv-goal-run:active:not(:disabled),
.mv-recent-chip:active,
.mv-mini-btn:active,
.mv-dep-link:active,
.mv-leaf:active {
  transform: scale(0.96);
}
@media (hover: none) {
  .mv-tbtn:active:not(:disabled),
  .mv-flag-btn:active,
  .mv-viewtab:active,
  .mv-goal-run:active:not(:disabled),
  .mv-recent-chip:active,
  .mv-mini-btn:active,
  .mv-dep-link:active,
  .mv-leaf:active {
    transform: none;
  }
  .mv-mod-acts {
    opacity: 1;
  }
}
</style>
