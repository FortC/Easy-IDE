<template>
  <div class="runbar">
    <!-- 核心运行控制区（固定不滚出视口：小锤子快构 + 配置选择 + 启动/调试/JRebel + 停止/重启） -->
    <div class="rb-core">
      <!-- 仿 IDEA 小锤子：快速构建前后端，无需重启直接生效（右键可选范围） -->
      <button
        class="rb-preset rb-rc-btn rb-hammer"
        :class="{ 'is-building': hammerBusy }"
        title="快速构建前后端（Ctrl+F9 · 免重启直接生效；右键可选仅后端/仅前端/全量）"
        @click="runHammer('auto')"
        @contextmenu.prevent="openHammerMenu($event)"
      >
        <Icon name="hammer" :size="13" />
      </button>

      <div class="rb-rc">
        <button
          ref="cfgBtn"
          class="rb-preset rb-rc-sel"
          :class="{ 'is-running': rcRunning, 'is-ready': rcReady }"
          :title="rcTitle"
          @mousedown.stop
          @click="onCfgBtnClick"
        >
          <Icon :name="rcIcon" :size="13" />
          <span class="rb-rc-name">{{ runConfigs.selected ? runConfigs.selected.name : t("rc.noCfg") }}</span>
          <span v-if="rcReady" class="rb-live-dot" />
          <span v-else-if="rcRunning" class="rb-blink-dot" />
          <Icon name="chevron-down" :size="11" />
        </button>

        <template v-if="runConfigs.selected">
          <div class="rb-rc-actions">
            <button
              class="rb-preset rb-rc-btn is-run"
              :title="t('rc.run')"
              @click="launchConfig('run')"
            >
              <Icon name="play" :size="13" />
            </button>
            <button
              class="rb-preset rb-rc-btn is-debug"
              :title="t('rc.debug')"
              @click="launchConfig('debug')"
            >
              <Icon name="bug" :size="13" />
            </button>
            <button
              class="rb-preset rb-rc-btn is-jrebel"
              :class="{ 'is-ready-tool': runConfigs.jrebelAvailable }"
              :title="jrebelRunTip"
              @click="launchConfig('jrebel')"
            >
              <Icon name="rocket" :size="13" />
            </button>
            <button
              class="rb-preset rb-rc-btn is-jrebel-dbg"
              :class="{ 'is-ready-tool': runConfigs.jrebelAvailable }"
              :title="jrebelDebugTip"
              @click="launchConfig('jrebel_debug')"
            >
              <Icon name="rocket" :size="12" />
              <span class="rb-rc-sub">D</span>
            </button>
          </div>
        </template>
      </div>

      <!-- 只要有进程在跑（含配置启动 / 已保存按钮 / AI 或 Maven 启动），立即常驻显式「停止 + 重启」 -->
      <div v-if="activeRun" class="rb-live-ops">
        <button
          class="rb-stop is-stop"
          :title="stopBtnTitle"
          @click="stopActive"
        >
          <Icon name="square" :size="11" />
          <span>{{ t("rb.stop") }}</span>
        </button>
        <button
          v-if="activeEntry"
          class="rb-stop is-restart"
          :class="{ 'is-ready': isCurrentReady }"
          :disabled="restarting"
          :title="restartBtnTitle"
          @click="restartActive"
        >
          <Icon name="refresh-cw" :size="11" />
          <span>{{ t("rb.restart") }}</span>
        </button>
      </div>
    </div>

    <!-- 已保存的动作按钮（B5.2）：独立横向滚动条，避免挤掉核心启停与右侧按钮 -->
    <div class="rb-group">
      <span v-if="saved.ordered.length" class="rb-sep" />

      <button
        v-for="a in saved.ordered"
        :key="a.id"
        class="rb-preset rb-saved"
        :class="stateClass(a)"
        :title="runTitle(a)"
        @click="onSavedClick(a)"
        @contextmenu.prevent="openMenu(a, $event)"
      >
        <Icon :name="a.icon" :size="13" />
        <span>{{ a.label }}</span>
        <!-- 已就绪：绿色常亮点 + pid -->
        <span v-if="isReady(a)" class="rb-live-dot" />
        <!-- 启动中：呼吸点（B2 的「能看出它在启动」） -->
        <span v-else-if="isRunning(a)" class="rb-blink-dot" />
      </button>

      <button
        v-if="!saved.ordered.length && !runConfigs.configs.length && !activeRun"
        class="rb-empty-hint"
        :title="t('rb.emptyHint')"
        @click="agent.openPanel()"
      >
        {{ t("rb.empty") }}
      </button>
    </div>

    <div class="rb-right">
      <!-- B6：热部署开关。开着且已接管进程时显示为绿点，让用户知道「改代码会自动重启」 -->
      <button
        class="rb-preset rb-hot"
        :class="{ 'is-on': hot.enabled && hot.managedCount > 0, 'is-busy': hot.compiling }"
        :title="hotTitle"
        @click="toggleHot"
      >
        <Icon name="refresh-cw" :size="13" />
        <span>{{ t("hr.short") }}</span>
        <span v-if="hot.compiling" class="rb-blink-dot" />
      </button>
      <!-- 内置动作收进「＋」菜单：需求要求「默认就保留 AI 对话框这里的命令」 -->
      <button ref="moreBtn" class="rb-preset rb-more" :title="t('rb.more')" @mousedown.stop @click="toggleMore">
        <Icon name="plus" :size="13" />
      </button>
      <button class="rb-preset rb-pkg" :title="t('pk.title')" @click="ui.pkgOpen = true">
        <Icon name="archive" :size="13" />
        <span>{{ t("pk.short") }}</span>
      </button>
      <button
        class="rb-console-btn"
        :class="{ 'has-running': consoleStore.running.length > 0 }"
        :title="t('cs.termBtnTitle')"
        @click="switchConsole()"
      >
        <Icon name="terminal" :size="13" />
        <span>{{ t("cs.tabTerminal") }}</span>
        <span v-if="consoleStore.running.length" class="rb-count">
          {{ consoleStore.running.length }}
        </span>
      </button>
    </div>

    <Teleport to="body">
      <!-- 运行配置选择下拉（IDEA 风格） -->
      <div v-if="cfgOpen" class="rb-menu rb-rc-menu" :style="cfgPos" @mousedown.stop>
        <button
          v-for="c in runConfigs.configs"
          :key="c.id"
          class="rb-menu-row"
          :class="{ 'is-selected': c.id === runConfigs.selected?.id }"
          @click="pickConfig(c.id)"
        >
          <Icon :name="c.kind === 'maven' ? 'package' : 'terminal'" :size="13" />
          <span class="rb-menu-name">{{ c.name }}</span>
          <span v-if="rcStateOf(c.id) === 'ready'" class="rb-live-dot" />
          <span v-else-if="rcStateOf(c.id) === 'running'" class="rb-blink-dot" />
          <Icon v-if="c.id === runConfigs.selected?.id" name="check" :size="12" class="rb-menu-check" />
        </button>
        <div v-if="runConfigs.configs.length" class="rb-menu-sep" />
        <button class="rb-menu-row" @click="openEditConfigs">
          <Icon name="sliders" :size="13" />
          <span>{{ t("rc.edit") }}</span>
        </button>
        <button class="rb-menu-row" @click="importIdeaQuick">
          <Icon name="download" :size="13" />
          <span>{{ t("rc.importIdea") }}</span>
        </button>
      </div>

      <!-- 内置动作下拉（run/debug/build… 走 AI 推理；Teleport 逃出 runbar overflow:hidden） -->
      <div v-if="moreOpen" class="rb-menu" :style="morePos" @mousedown.stop>
        <button v-for="a in builtin" :key="a.key" class="rb-menu-row" @click="onBuiltin(a.key)">
          <Icon :name="a.icon" :size="13" />
          <span>{{ t(a.label) }}</span>
          <span v-if="recipeBadge(a.key)" class="rb-menu-badge">{{ t("rb.recipe") }}</span>
        </button>
      </div>

      <!-- 按钮右键菜单：重命名 / 停止关联进程 / 删除 -->
      <div v-if="menuFor" class="rb-menu" :style="menuPos" @mousedown.stop>
        <button class="rb-menu-row" @click="startRename(menuFor)">
          <Icon name="pencil" :size="13" /><span>{{ t("rb.rename") }}</span>
        </button>
        <button
          v-if="consoleStore.activeOf(runKeyOf(menuFor))"
          class="rb-menu-row"
          @click="stopAction(menuFor); menuFor = null"
        >
          <Icon name="square" :size="13" /><span>{{ t("rb.stop") }}</span>
        </button>
        <button class="rb-menu-row is-danger" @click="removeSaved(menuFor.id)">
          <Icon name="eraser" :size="13" /><span>{{ t("rb.delete") }}</span>
        </button>
      </div>

      <!-- 小锤子右键菜单：按范围免重启构建 -->
      <div v-if="hammerOpen" class="rb-menu" :style="hammerPos" @mousedown.stop>
        <button class="rb-menu-row" @click="runHammer('auto')">
          <Icon name="hammer" :size="13" /><span>快速构建当前变更（免重启）</span>
        </button>
        <button class="rb-menu-row" @click="runHammer('backend')">
          <Icon name="coffee" :size="13" /><span>仅快速编译后端（热生效）</span>
        </button>
        <button class="rb-menu-row" @click="runHammer('frontend')">
          <Icon name="code" :size="13" /><span>仅同步 / 构建前端资源</span>
        </button>
        <button class="rb-menu-row" @click="runHammer('all')">
          <Icon name="layers" :size="13" /><span>构建全部模块（前后端）</span>
        </button>
      </div>
    </Teleport>

    <InputDialog
      v-if="renaming"
      :title="t('rb.renameTitle')"
      :initial="renaming.label"
      @confirm="confirmRename"
      @cancel="renaming = null"
    />
  </div>
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, onUnmounted, ref, watch } from "vue";
import Icon from "../common/Icon.vue";

const InputDialog = defineAsyncComponent(() => import("../common/InputDialog.vue"));
import { useAgentStore } from "../../stores/agent";
import { useUiStore } from "../../stores/ui";
import { useEditorStore } from "../../stores/editor";
import { useConsoleStore, type ConsoleRun } from "../../stores/console";
import { useRecipeStore } from "../../stores/recipe";
import { useProjectStore } from "../../stores/project";
import { useSavedActionsStore, type SavedAction } from "../../stores/savedActions";
import { useHotReloadStore } from "../../stores/hotReload";
import { useRunConfigStore, runConfigActionKey } from "../../stores/runConfigs";
import { useVaultStore } from "../../stores/vault";
import {
  DEV_ACTIONS,
  RECIPE_ACTIONS,
  type DevAction,
} from "../../stores/actions";
import type { RunConfig, RunMode } from "../../types";
import { t, tf } from "../../i18n";

const agent = useAgentStore();
const ui = useUiStore();
const editor = useEditorStore();
const consoleStore = useConsoleStore();
const recipeStore = useRecipeStore();
const projectStore = useProjectStore();
const saved = useSavedActionsStore();
const hot = useHotReloadStore();
const runConfigs = useRunConfigStore();
const vault = useVaultStore();

/** 标题要说清「它到底做了什么」，避免用户误以为是字节码热替换 */
const hotTitle = computed(() => {
  if (hot.compiling) return t("hr.compiling");
  if (!hot.enabled) return t("hr.offTip");
  if (hot.hasJRebelManaged) return t("rc.jrebelHotTip");
  if (hot.managedCount > 0) return tf("hr.onTip", { n: hot.managedCount });
  return t("hr.idleTip");
});

function toggleHot() {
  hot.enabled = !hot.enabled;
  if (!hot.enabled) hot.dispose();
  ui.notify(hot.enabled ? t("hr.enabled") : t("hr.disabled"), "success");
}

onMounted(() => {
  void projectStore.refresh();
  void recipeStore.refresh();
  void saved.load();
  void runConfigs.load();
  window.addEventListener("mousedown", closeMenus);
});
watch(
  () => vault.root,
  (root) => {
    if (root) {
      void projectStore.refresh();
      void recipeStore.refresh();
      void saved.load();
      void runConfigs.load();
    }
  },
);
// 点空白处收起菜单
onUnmounted(() => {
  window.removeEventListener("mousedown", closeMenus);
});

/** 内置动作（走 AI 推理）默认收进「＋」菜单，不占用头部空间 */
const builtin = computed(() => DEV_ACTIONS);
const cfgOpen = ref(false);
const cfgBtn = ref<HTMLElement>();
const cfgPos = ref({ left: "0px", top: "30px" });
const moreOpen = ref(false);
const moreBtn = ref<HTMLElement>();
const morePos = ref({ left: "0px", top: "30px" });
const menuFor = ref<SavedAction | null>(null);
const menuPos = ref({ left: "0px", top: "30px" });
const hammerOpen = ref(false);
const hammerBusy = ref(false);
const hammerPos = ref({ left: "8px", top: "34px" });
const renaming = ref<SavedAction | null>(null);

function openHammerMenu(e: MouseEvent) {
  cfgOpen.value = false;
  moreOpen.value = false;
  menuFor.value = null;
  hammerPos.value = { left: Math.max(8, Math.min(e.clientX, window.innerWidth - 220)) + "px", top: "34px" };
  hammerOpen.value = true;
}

async function runHammer(mode: "auto" | "backend" | "frontend" | "all") {
  hammerOpen.value = false;
  if (hammerBusy.value) return;
  hammerBusy.value = true;
  try {
    const { quickHotBuild } = await import("../../lib/quickBuild");
    await quickHotBuild(mode);
  } finally {
    hammerBusy.value = false;
  }
}

const rcIcon = computed(() => {
  const sel = runConfigs.selected;
  if (!sel) return "sliders";
  return sel.kind === "maven" ? "package" : "terminal";
});
function rcStateOf(id: string): "ready" | "running" | null {
  const st = consoleStore.activeOf(runConfigActionKey(id, vault.root))?.status;
  return st === "ready" || st === "running" ? st : null;
}
const rcReady = computed(() => (runConfigs.selected ? rcStateOf(runConfigs.selected.id) === "ready" : false));
const rcRunning = computed(() => (runConfigs.selected ? rcStateOf(runConfigs.selected.id) === "running" : false));
const rcTitle = computed(() => {
  const sel = runConfigs.selected;
  if (!sel) return t("rc.edit");
  const lines = [sel.name];
  if (sel.working_dir) lines.push(sel.working_dir);
  if (sel.command) lines.push(sel.command);
  const r = consoleStore.activeOf(runConfigActionKey(sel.id, vault.root));
  if (r?.status === "ready") lines.push(tf("rb.readyTip", { pid: r.pid }));
  else if (r?.status === "running") lines.push(tf("rb.startingTip", { pid: r.pid }));
  return lines.join("\n");
});
const jrebelRunTip = computed(() =>
  runConfigs.jrebelAvailable
    ? `${t("rc.jrebelRun")} (${runConfigs.jrebel?.source ?? "JRebel"})`
    : `${t("rc.jrebelRun")} — ${t("rc.jrebelMiss")}`,
);
const jrebelDebugTip = computed(() =>
  runConfigs.jrebelAvailable
    ? `${t("rc.jrebelDebug")} (${runConfigs.jrebel?.source ?? "JRebel"})`
    : `${t("rc.jrebelDebug")} — ${t("rc.jrebelMiss")}`,
);

function onCfgBtnClick() {
  if (!runConfigs.configs.length) {
    runConfigs.openDialog();
    return;
  }
  if (cfgOpen.value) {
    cfgOpen.value = false;
    return;
  }
  moreOpen.value = false;
  menuFor.value = null;
  const rect = cfgBtn.value?.getBoundingClientRect();
  if (rect) {
    const left = Math.max(8, Math.min(rect.left, window.innerWidth - 230));
    cfgPos.value = { left: left + "px", top: rect.bottom + 4 + "px" };
  }
  cfgOpen.value = true;
}

function pickConfig(id: string) {
  cfgOpen.value = false;
  void runConfigs.select(id);
}
function openEditConfigs() {
  cfgOpen.value = false;
  runConfigs.openDialog();
}
async function importIdeaQuick() {
  cfgOpen.value = false;
  const n = await runConfigs.importFromIdea();
  ui.notify(n > 0 ? tf("rc.importDone", { n }) : t("rc.importNone"), n > 0 ? "success" : "info");
}
async function launchConfig(mode: RunMode) {
  const sel = runConfigs.selected;
  if (!sel) {
    runConfigs.openDialog();
    return;
  }
  await runConfigs.execute(sel.id, mode);
}

function toggleMore() {
  if (moreOpen.value) {
    moreOpen.value = false;
    return;
  }
  cfgOpen.value = false;
  menuFor.value = null;
  const rect = moreBtn.value?.getBoundingClientRect();
  if (rect) {
    const left = Math.max(8, Math.min(rect.left, window.innerWidth - 190));
    morePos.value = { left: left + "px", top: rect.bottom + 4 + "px" };
  }
  moreOpen.value = true;
}

function closeMenus() {
  cfgOpen.value = false;
  moreOpen.value = false;
  menuFor.value = null;
  hammerOpen.value = false;
}

type ActiveEntry =
  | { kind: "rc"; config: RunConfig; run: ConsoleRun }
  | { kind: "saved"; action: SavedAction; run: ConsoleRun }
  | { kind: "console"; run: ConsoleRun };

const restarting = ref(false);

const activeEntry = computed<ActiveEntry | null>(() => {
  const sel = runConfigs.selected;
  if (sel) {
    const r = consoleStore.activeOf(runConfigActionKey(sel.id, vault.root));
    if (r) return { kind: "rc", config: sel, run: r };
  }
  for (const c of runConfigs.configs) {
    const r = consoleStore.activeOf(runConfigActionKey(c.id, vault.root));
    if (r) return { kind: "rc", config: c, run: r };
  }
  for (const a of saved.ordered) {
    const r = consoleStore.activeOf(runKeyOf(a));
    if (r) return { kind: "saved", action: a, run: r };
  }
  // 兜底：AI / 配方 / Maven / 构建菜单启动的运行中进程同样提供显式「停止 / 重启」
  const runningList = consoleStore.running;
  if (runningList.length > 0) {
    return { kind: "console", run: runningList[runningList.length - 1] };
  }
  return null;
});

/** 找到当前有进程在跑的运行项（保证「停止/重启」按钮位置稳定） */
const activeRun = computed<ConsoleRun | null>(() => activeEntry.value?.run ?? null);

const stopBtnTitle = computed(() => {
  const r = activeRun.value;
  if (!r) return t("rb.stopTitle");
  const name = r.label || r.command;
  return `${t("rb.stopTitle")} · ${name}${r.pid ? ` (PID ${r.pid})` : ""}`;
});
const restartBtnTitle = computed(() => {
  const r = activeRun.value;
  if (!r) return t("rb.restartTitle");
  const name = r.label || r.command;
  return `${t("rb.restartTitle")} · ${name}`;
});

function runKeyOf(a: SavedAction): string {
  return a.actionKey ?? `btn:${a.id}`;
}
function isRunning(a: SavedAction): boolean {
  return consoleStore.activeOf(runKeyOf(a))?.status === "running";
}
function isReady(a: SavedAction): boolean {
  return consoleStore.activeOf(runKeyOf(a))?.status === "ready";
}
const isCurrentReady = computed(() => activeRun.value?.status === "ready");

function stateClass(a: SavedAction): Record<string, boolean> {
  return {
    "is-running": isRunning(a),
    "is-ready": isReady(a),
  };
}

/** hover 提示：显示实际命令与运行状态（B2 的信息可见性） */
function runTitle(a: SavedAction): string {
  const r = consoleStore.activeOf(runKeyOf(a));
  const bits: string[] = [];
  if (a.kind === "prompt") bits.push(a.prompt ?? "");
  else bits.push(a.command ?? "");
  if (r) {
    if (r.status === "ready") bits.push(tf("rb.readyTip", { pid: r.pid }));
    else if (r.status === "running") bits.push(tf("rb.startingTip", { pid: r.pid }));
  } else {
    const last = consoleStore.lastOf(runKeyOf(a));
    if (last && last.status !== "running") {
      bits.push(tf("rb.lastExit", { code: last.code ?? "-" }));
    }
  }
  return bits.filter(Boolean).join("\n");
}

async function onSavedClick(a: SavedAction) {
  const r = await saved.execute(a);
  if (!r.ok) ui.notify(r.message, "error");
  const run = consoleStore.activeOf(runKeyOf(a));
  if (run && !run.action) run.action = runKeyOf(a);
}

async function confirmStopRun(runId: number, name: string) {
  const ok = await ui.confirm(`确定停止正在运行的「${name}」？`, {
    title: "确认停止",
    danger: true,
    confirmText: "停止",
  });
  if (!ok) return;
  consoleStore.stop(runId);
  ui.notify(`已停止「${name}」`, "info");
}

function stopAction(a: SavedAction) {
  const r = consoleStore.activeOf(runKeyOf(a));
  if (r) void confirmStopRun(r.id, a.label);
}

function stopActive() {
  const r = activeRun.value;
  if (r) void confirmStopRun(r.id, r.label || r.command);
}

async function restartActive() {
  const entry = activeEntry.value;
  if (!entry || restarting.value) return;
  restarting.value = true;
  try {
    consoleStore.stop(entry.run.id);
    await consoleStore.waitExit(entry.run.id, 5000);
    if (entry.kind === "rc") {
      const mode = runConfigs.lastMode[entry.config.id] ?? "run";
      await runConfigs.execute(entry.config.id, mode);
      return;
    }
    if (entry.kind === "saved") {
      const r = await saved.execute(entry.action);
      if (!r.ok) ui.notify(r.message, "error");
      return;
    }
    await consoleStore.spawn(entry.run.command, {
      action: entry.run.action,
      label: entry.run.label,
      background: entry.run.background,
      readyPattern: entry.run.readyPattern,
    });
  } catch (e) {
    ui.notify(String(e), "error");
  } finally {
    restarting.value = false;
  }
}

function startRename(a: SavedAction) {
  menuFor.value = null;
  renaming.value = a;
}

async function confirmRename(label: string) {
  const a = renaming.value;
  renaming.value = null;
  if (!a || !label.trim()) return;
  await saved.update(a.id, { label: label.trim() });
}

/** 内置动作：走配方快速通道 → 回落 AI 推理 */
async function onBuiltin(key: string) {
  moreOpen.value = false;
  const k = key as DevAction;
  if (RECIPE_ACTIONS.includes(k)) {
    const handled = await recipeStore.runFast(k);
    if (handled) return;
  }
  const { devPrompt, staleNoteOf } = await import("../../lib/actionPrompts");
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

function openMenu(a: SavedAction, e: MouseEvent) {
  e.preventDefault();
  moreOpen.value = false;
  const host = (e.currentTarget as HTMLElement).getBoundingClientRect();
  const left = Math.max(8, Math.min(host.left, window.innerWidth - 190));
  menuPos.value = { left: left + "px", top: host.bottom + 2 + "px" };
  menuFor.value = a;
}

async function removeSaved(id: string) {
  menuFor.value = null;
  const a = saved.actions.find((x) => x.id === id);
  const running = (a ? consoleStore.activeOf(runKeyOf(a)) : null) ?? consoleStore.activeOf(`btn:${id}`);
  const msg = running
    ? `「${a?.label ?? "该按钮"}」关联的进程正在运行，删除将同时停止该进程，确定继续？`
    : `确定删除快捷按钮「${a?.label ?? "该按钮"}」？`;
  const ok = await ui.confirm(msg, { title: "确认删除", danger: true, confirmText: "删除" });
  if (!ok) return;
  if (running) consoleStore.stop(running.id);
  await saved.remove(id);
  ui.notify(`已删除「${a?.label ?? "按钮"}」`, "info");
}

function recipeBadge(key: string): boolean {
  if (!RECIPE_ACTIONS.includes(key as DevAction)) return false;
  const st = recipeStore.statusOf(key as DevAction);
  return !!st?.valid;
}

/** 切换控制台（已展开则收起；展开时直落终端页签） */
function switchConsole() {
  if (ui.consoleVisible) {
    ui.consoleVisible = false;
  } else {
    ui.consoleTab = "terminal";
    ui.consoleVisible = true;
  }
}
</script>

<style scoped>
.runbar {
  height: 34px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 8px;
  background: var(--background-secondary);
  border-bottom: 1px solid var(--background-modifier-border);
  /* 关键（B5.3）：作为 column flex 子项必须显式允许收缩 + 裁剪 */
  min-width: 0;
  width: 100%;
  overflow: hidden;
  position: relative;
  z-index: 2;
}
.rb-core {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex: 0 1 auto;
  min-width: 0;
}
.rb-group {
  display: flex;
  align-items: center;
  gap: 2px;
  /* 没有 min-width:0 时 flex item 默认 min-width:auto，overflow-x 永不触发 */
  min-width: 0;
  flex: 1 1 0;
  overflow-x: auto;
  scrollbar-width: none;
}
.rb-group::-webkit-scrollbar {
  display: none;
}
.rb-preset {
  height: 24px;
  padding: 0 8px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  font-size: var(--font-ui-size);
  white-space: nowrap;
  flex-shrink: 0;
  transition: background var(--anim-hover), color var(--anim-hover), border-color var(--anim-hover), transform var(--anim-press);
}
.rb-preset:hover:not(:disabled) {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.rb-preset:active:not(:disabled) {
  transform: scale(0.96);
}
@media (hover: none) {
  .rb-preset:active:not(:disabled) {
    transform: none;
  }
}
.rb-preset:disabled {
  opacity: 0.45;
}

/* ---- IDEA 风格运行/调试配置区 ---- */
.rb-rc {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  min-width: 0;
  flex: 0 1 auto;
}
.rb-rc-sel {
  max-width: clamp(92px, 16vw, 184px);
  min-width: 64px;
  flex: 0 1 auto;
  padding: 0 7px;
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-normal);
}
.rb-rc-actions {
  display: inline-flex;
  align-items: center;
  gap: 1px;
  flex-shrink: 0;
  padding: 1px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
}
.rb-rc-actions .rb-rc-btn {
  height: 20px;
}
.rb-live-ops {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
  animation: rb-ops-in var(--dur-fast) var(--anim-ease-out);
}
@keyframes rb-ops-in {
  from {
    opacity: 0;
    transform: translateX(-4px);
  }
}
.rb-rc-sel.is-running {
  color: var(--text-success);
  border-color: var(--text-success);
}
.rb-rc-sel.is-ready {
  color: var(--text-success);
  border-color: var(--text-success);
  box-shadow: inset 0 -2px 0 var(--text-success);
}
.rb-rc-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.rb-rc-btn {
  padding: 0 6px;
  gap: 2px;
}
.rb-hammer {
  color: var(--text-success);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
}
.rb-hammer:hover {
  border-color: var(--text-success);
  background: var(--background-modifier-hover);
}
.rb-hammer.is-building {
  color: var(--interactive-accent);
  border-color: var(--interactive-accent);
  opacity: 0.78;
}
.rb-rc-btn.is-run:hover {
  color: var(--text-success);
}
.rb-rc-btn.is-debug:hover {
  color: var(--text-accent);
}
.rb-rc-btn.is-jrebel.is-ready-tool,
.rb-rc-btn.is-jrebel-dbg.is-ready-tool {
  color: var(--text-success);
}
.rb-rc-sub {
  font-size: 9px;
  font-weight: 700;
  line-height: 1;
  opacity: 0.85;
}
.rb-sep {
  width: 1px;
  height: 14px;
  margin: 0 4px;
  background: var(--background-modifier-border);
  flex-shrink: 0;
}

/* ---- B2 三态：idle 常态 / running 启动中 / ready 已就绪 ---- */
.rb-saved.is-running {
  color: var(--text-success);
  background: var(--background-modifier-hover);
}
.rb-saved.is-ready {
  color: var(--text-success);
  box-shadow: inset 0 -2px 0 var(--text-success);
}
.rb-live-dot,
.rb-blink-dot {
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--text-success);
  flex-shrink: 0;
}
/* 启动中：呼吸点（只动 opacity，走合成器 —— 动效红线1） */
.rb-blink-dot {
  animation: rb-blink var(--anim-loop) infinite;
}
@keyframes rb-blink {
  0%,
  100% {
    opacity: 1;
  }
  50% {
    opacity: 0.25;
  }
}
/* 尊重系统减弱动效设置 */
@media (prefers-reduced-motion: reduce) {
  .rb-blink-dot {
    animation: none;
    opacity: 0.6;
  }
}

/* ---- 停止 / 重启 ---- */
.rb-stop {
  height: 24px;
  padding: 0 8px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-s);
  background: var(--background-primary);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  white-space: nowrap;
  flex-shrink: 0;
  transition: background var(--anim-hover), color var(--anim-hover), border-color var(--anim-hover), transform var(--anim-press);
}
.rb-stop:hover:not(:disabled) {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.rb-stop.is-stop {
  color: var(--text-error);
  border-color: var(--background-modifier-border-hover);
}
.rb-stop.is-stop:hover:not(:disabled) {
  border-color: var(--text-error);
  color: var(--text-error);
}
.rb-stop:active:not(:disabled) {
  transform: scale(0.96);
}
.rb-stop:disabled {
  opacity: 0.45;
  pointer-events: none;
}
@media (hover: none) {
  .rb-stop:active {
    transform: none;
  }
}
.rb-stop.is-ready {
  color: var(--text-success);
  border-color: var(--text-success);
}

.rb-empty-hint {
  height: 24px;
  padding: 0 9px;
  border: 0;
  background: transparent;
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  white-space: nowrap;
  flex-shrink: 0;
  cursor: pointer;
}
.rb-empty-hint:hover {
  color: var(--text-muted);
}

.rb-more {
  padding: 0 7px;
}
/* ---- B6 热部署开关 ---- */
.rb-hot {
  padding: 0 7px;
  gap: 4px;
}
.rb-hot.is-on {
  color: var(--text-success);
}
/* 编译中：底部 inset 描边，不改变盒子尺寸，避免切换时行宽跳动 */
.rb-hot.is-busy {
  box-shadow: inset 0 -1px 0 currentColor;
}
.rb-count {
  min-width: 14px;
  padding: 0 4px;
  border-radius: 7px;
  background: var(--text-success);
  color: var(--background-primary);
  font-size: 10px;
  font-weight: 700;
  text-align: center;
}
/* 终端按钮：与 .rb-preset 同款 inline-flex，避免缺样式导致图标/文字被浏览器默认按钮布局拆成两行 */
.rb-console-btn {
  height: 24px;
  padding: 0 9px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  border: 0;
  background: transparent;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  font-size: var(--font-ui-size);
  white-space: nowrap;
  flex-shrink: 0;
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.rb-console-btn:hover:not(:disabled) {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.rb-console-btn:active:not(:disabled) {
  transform: scale(0.96);
}
@media (hover: none) {
  .rb-console-btn:active:not(:disabled) {
    transform: none;
  }
}
.rb-console-btn.has-running {
  color: var(--text-success);
}

.rb-right {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

/* ---- 下拉菜单（Teleport 到 body，避免被 runbar overflow:hidden 裁剪） ---- */
.rb-menu {
  position: fixed;
  z-index: 220;
  min-width: 170px;
  padding: 4px;
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  background: var(--background-secondary);
  box-shadow: var(--shadow-l2);
  animation: rb-menu-in var(--anim-enter);
}
@keyframes rb-menu-in {
  from {
    opacity: 0;
    transform: translateY(-4px);
  }
}
.rb-menu-row {
  display: flex;
  align-items: center;
  gap: 7px;
  width: 100%;
  padding: 5px 8px;
  border: 0;
  border-radius: var(--radius-s);
  background: transparent;
  color: var(--text-normal);
  font-size: var(--font-ui-size);
  text-align: left;
  cursor: pointer;
  transition: background var(--anim-hover);
}
.rb-menu-row:hover {
  background: var(--background-modifier-hover);
}
.rb-menu-row:active {
  transform: scale(0.98);
}
@media (hover: none) {
  .rb-menu-row:active {
    transform: none;
  }
}
.rb-menu-row.is-danger {
  color: var(--text-error);
}
.rb-menu-badge {
  margin-left: auto;
  font-size: 10px;
  color: var(--text-accent);
}
.rb-rc-menu {
  min-width: 210px;
  max-width: 300px;
}
.rb-menu-row.is-selected {
  background: var(--background-modifier-hover);
  font-weight: 500;
}
.rb-menu-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.rb-menu-check {
  color: var(--text-accent);
  flex-shrink: 0;
}
.rb-menu-sep {
  height: 1px;
  margin: 4px 6px;
  background: var(--background-modifier-border);
}
</style>
