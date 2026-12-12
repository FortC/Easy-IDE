<template>
  <div class="tm-wrap">
    <!-- 顶部团队选择与工具条 -->
    <div class="tm-bar">
      <select
        class="tm-select"
        :value="team.active?.id ?? ''"
        @change="onSelectTeam"
      >
        <option v-for="r in team.runs" :key="r.id" :value="r.id">
          {{ statusIconText(r.status) }} {{ r.title }}（{{ doneCount(r) }}/{{ r.tasks.length }}）
        </option>
      </select>
      <button class="tm-ibtn" title="新建协作团队" @click="team.createDraft()">
        <Icon name="plus" :size="13" />
      </button>
      <button class="tm-ibtn" title="重新扫描本机 AI CLI" @click="onRefreshClis">
        <Icon name="refresh-cw" :size="12" />
      </button>
      <button class="tm-ibtn" title="配置 AI CLI 与调度模板" @click="ui.openSettings('ai')">
        <Icon name="sliders" :size="12" />
      </button>
      <button
        v-if="team.active"
        class="tm-ibtn tm-danger"
        title="删除当前团队"
        @click="team.deleteTeam(team.active.id)"
      >
        <Icon name="trash-2" :size="12" />
      </button>
    </div>

    <!-- 已探测可用 CLI 状态条 -->
    <div class="tm-cli-strip">
      <span class="tm-cli-lbl">可用引擎：</span>
      <span class="tm-cli-pill is-ready">内置 API</span>
      <span
        v-for="c in team.clis"
        :key="c.id"
        class="tm-cli-pill"
        :class="{ 'is-ready': c.found }"
        :title="c.found ? `${c.path}\n模板：${c.task_template}` : `未检测到 ${c.command}，可在 设置 → AI 查看安装指引`"
      >
        <span class="tm-dot" :class="{ 'is-on': c.found }" />
        {{ c.name }}
      </span>
    </div>

    <div v-if="team.active" class="tm-scroll">
      <!-- 阶段 A：创建 / 编辑团队分工 -->
      <template v-if="team.editing || team.active.status === 'draft'">
        <div class="tm-sec">
          <div class="tm-sec-hd">
            <span>总任务目标</span>
            <div class="tm-mode-seg">
              <button
                class="tm-mode-btn"
                :class="{ 'is-on': team.active.mode === 'parallel' }"
                title="所有成员并发执行，效率最高"
                @click="setMode('parallel')"
              >
                并行调度
              </button>
              <button
                class="tm-mode-btn"
                :class="{ 'is-on': team.active.mode === 'sequential' }"
                title="按顺序依次执行，上一步结果自动注入下一步上下文"
                @click="setMode('sequential')"
              >
                串行接力
              </button>
            </div>
          </div>
          <textarea
            v-model="team.active.goal"
            class="tm-goal"
            rows="2"
            placeholder="描述要团队协作完成的任务，例如：梳理订单导出模块、补齐异常校验并生成单元测试…"
            @change="team.schedulePersist()"
          />
          <div class="tm-presets">
            <button class="tm-chip" @click="team.applyTemplate('arch-dev-review')">架构+开发+审查</button>
            <button class="tm-chip" @click="team.applyTemplate('dev-test-doc')">开发+测试+文档</button>
            <button class="tm-chip" @click="team.applyTemplate('dual-review')">双模型交叉评审</button>
            <button class="tm-chip is-ai" :disabled="planning || !team.active.goal.trim()" @click="onAiPlan">
              <Icon name="zap" :size="11" />
              {{ planning ? "拆解中…" : "AI 自动拆解" }}
            </button>
          </div>
        </div>

        <!-- 成员分工清单 -->
        <div class="tm-members">
          <div v-for="(task, idx) in team.active.tasks" :key="task.id" class="tm-mcard">
            <div class="tm-mcard-top">
              <span class="tm-mstep">{{ idx + 1 }}</span>
              <input
                v-model="task.role"
                class="tm-role-in"
                type="text"
                placeholder="角色名（如 架构分析）"
                @change="team.schedulePersist()"
              />
              <select
                class="tm-cli-sel"
                :value="task.cli_id"
                @change="onMemberCliChange(task, $event)"
              >
                <option v-for="engine in team.modelEngines" :key="engine.id" :value="engine.id">{{ engine.name }}</option>
                <option v-for="c in team.clis" :key="c.id" :value="c.id">
                  {{ c.found ? "● " : "○ " }}{{ c.name }}{{ c.acp ? " · ACP" : "" }}{{ c.found ? "" : "（未安装）" }}
                </option>
              </select>
              <button
                v-if="team.active.tasks.length > 1"
                class="tm-rm-btn"
                title="移除成员"
                @click="team.removeMember(task.id)"
              >
                <Icon name="x" :size="11" />
              </button>
            </div>
            <textarea
              v-model="task.prompt"
              class="tm-prompt-in"
              rows="2"
              placeholder="该成员负责的子任务指令…"
              @change="team.schedulePersist()"
            />
          </div>

          <button class="tm-add-btn" @click="team.addMember()">
            <Icon name="plus" :size="12" /> 添加团队成员
          </button>
        </div>

        <!-- 内联启动确认门（AGENTS.md 安全红线：执行 CLI 前必须内联确认命令） -->
        <div v-if="team.pendingConfirmTeamId === team.active.id" class="tm-confirm">
          <div class="tm-confirm-hd">
            <Icon name="alert-triangle" :size="13" />
            <span>启动确认（{{ team.active.mode === "parallel" ? "并行并发" : "串行接力" }} · {{ team.active.tasks.length }} 个成员）</span>
          </div>
          <div class="tm-confirm-list">
            <div v-for="(t, i) in team.active.tasks" :key="t.id" class="tm-confirm-row">
              <span class="tm-c-role">{{ i + 1 }}. {{ t.role }}</span>
              <code class="tm-c-cmd" :title="t.command_preview">{{ t.command_preview }}</code>
            </div>
          </div>
          <div class="tm-confirm-ops">
            <button class="emd-btn emd-btn-sm emd-btn-accent" @click="team.confirmLaunch(team.active.id)">
              <Icon name="play" :size="11" /> 确认启动团队
            </button>
            <button class="emd-btn emd-btn-sm" @click="team.cancelConfirm()">取消</button>
          </div>
        </div>

        <div v-else class="tm-launch-bar">
          <button
            v-if="team.active.status !== 'draft'"
            class="emd-btn emd-btn-sm"
            @click="team.editing = false"
          >
            返回进度看板
          </button>
          <button class="emd-btn emd-btn-sm emd-btn-accent tm-launch-btn" @click="onRequestLaunch">
            <Icon name="play" :size="12" /> 预览并启动团队（{{ team.active.tasks.length }} 人）
          </button>
        </div>
      </template>

      <!-- 阶段 B：团队任务执行进度与完成情况看板 -->
      <template v-else>
        <div class="tm-summary">
          <div class="tm-sum-top">
            <span class="tm-sum-title" :title="team.active.goal">{{ team.active.title }}</span>
            <span class="tm-tag-mode">{{ team.active.mode === "parallel" ? "并行" : "串行" }}</span>
            <span class="tm-st-badge" :class="'st-' + team.active.status">
              <span v-if="team.active.status === 'running'" class="tm-dots"><i /><i /><i /></span>
              {{ statusLabel(team.active.status) }}
            </span>
          </div>

          <!-- 进度条（仅用 transform: scaleX，严守动效红线不改 width） -->
          <div class="tm-progress-track" role="progressbar" aria-label="任务完成进度"
            :aria-valuenow="team.activeStats.done + team.activeStats.failed + team.activeStats.cancelled" :aria-valuemin="0" :aria-valuemax="team.activeStats.total || 1">
            <div
              class="tm-progress-fill"
              :class="'st-' + team.active.status"
              :style="{ transform: `scaleX(${team.activeStats.ratio})` }"
            />
          </div>

          <div class="tm-sum-meta">
            <span>已完成 {{ team.activeStats.done }}/{{ team.activeStats.total }}</span>
            <span v-if="team.activeStats.running">运行中 {{ team.activeStats.running }}</span>
            <span v-if="team.activeStats.failed" class="is-err">失败 {{ team.activeStats.failed }}</span>
            <span v-if="team.activeStats.totalMs > 0" class="tm-ms">{{ fmtDuration(team.activeStats.totalMs) }}</span>
          </div>

          <div class="tm-sum-ops">
            <button
              v-if="team.active.status === 'running'"
              class="emd-btn emd-btn-sm emd-btn-danger"
              @click="confirmStopTeam(team.active.id)"
            >
              <Icon name="square" :size="11" /> 全部停止
            </button>
            <button
              v-if="team.active.status !== 'running' && (team.activeStats.failed > 0 || team.activeStats.cancelled > 0)"
              class="emd-btn emd-btn-sm"
              @click="team.confirmLaunch(team.active.id, true)"
            >
              <Icon name="refresh-cw" :size="11" /> 重跑失败项
            </button>
            <button
              v-if="team.active.status !== 'running'"
              class="emd-btn emd-btn-sm"
              @click="team.editing = true"
            >
              <Icon name="pencil" :size="11" /> 编辑分工
            </button>
            <button
              v-if="team.activeStats.done > 0"
              class="emd-btn emd-btn-sm emd-btn-accent"
              title="将所有成员的完成结果发送给主对话，让 AI 汇总最终结论"
              @click="onSummarize"
            >
              <Icon name="zap" :size="11" /> 汇总到主对话
            </button>
            <button class="emd-btn emd-btn-sm" title="复制团队完整报告" @click="copyReport">
              <Icon name="copy" :size="11" />
            </button>
          </div>
        </div>

        <div class="tm-board-filters" role="group" aria-label="筛选团队任务">
          <button v-for="filter in filters" :key="filter.key" :aria-pressed="boardFilter === filter.key"
            @click="boardFilter = filter.key">{{ filter.label }} <span>{{ filter.count }}</span></button>
        </div>
        <div class="tm-task-list">
          <p v-if="!visibleTasks.length" class="tm-empty" role="status">当前筛选下没有任务</p>
          <div
            v-for="{ task, position } in visibleTasks"
            :key="task.id"
            class="tm-tcard"
            :class="'st-' + task.status"
          >
            <button class="tm-tcard-head" :aria-expanded="isExpanded(task)" @click="toggleExpand(task)">
              <span class="tm-mstep">{{ position }}</span>
              <span class="tm-trole">{{ task.role }}</span>
              <span class="tm-tcli">{{ task.cli_name }}</span>
              <span class="tm-tstat" :class="'st-' + task.status">
                <span v-if="task.status === 'running'" class="tm-dots"><i /><i /><i /></span>
                <Icon v-else-if="task.status === 'done'" name="check" :size="11" />
                <Icon v-else-if="task.status === 'failed'" name="alert-triangle" :size="11" />
                {{ taskStatusLabel(task.status) }}
              </span>
              <span v-if="task.duration_ms != null" class="tm-tdur">{{ fmtDuration(task.duration_ms) }}</span>
              <Icon name="chevron-right" :size="12" class="tm-chev" />
            </button>

            <div class="tm-tsub">
              <span class="tm-tsub-txt" :title="task.prompt">{{ task.prompt }}</span>
              <button
                v-if="task.status === 'running'"
                class="tm-mini-op is-err"
                title="停止该成员"
                @click.stop="confirmStopTask(team.active.id, task)"
              >
                停止
              </button>
              <button
                v-else
                class="tm-mini-op"
                title="重新执行该成员"
                @click.stop="team.retryTask(team.active.id, task.id)"
              >
                重试
              </button>
            </div>

            <div v-if="isExpanded(task)" class="tm-tbody">
              <div v-if="task.command_preview" class="tm-tcmd">
                <code>{{ task.command_preview }}</code>
                <button v-if="task.output" class="tm-copy-out" @click="copyOutput(task.output)">复制输出</button>
              </div>
              <div v-if="task.error && task.status === 'failed'" class="tm-terr">{{ task.error }}</div>
              <button v-if="task.output.length > previewChars" class="tm-mini-op" :aria-expanded="!!fullOutput[task.id]"
                @click="fullOutput[task.id] = !fullOutput[task.id]">{{ fullOutput[task.id] ? "仅看最近输出" : "查看完整输出" }}</button>
              <pre class="tm-tlog">{{ (fullOutput[task.id] ? task.output : task.output.slice(-previewChars)) || (task.status === "running" ? "等待成员输出…" : "暂无输出") }}</pre>
            </div>
          </div>
        </div>
      </template>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import Icon from "../common/Icon.vue";
import { useTeamStore } from "../../stores/team";
import { useUiStore } from "../../stores/ui";
import type { TeamRunDoc, TeamTaskDoc } from "../../types";

const emit = defineEmits<{ summarize: [prompt: string] }>();

const team = useTeamStore();
const ui = useUiStore();
const planning = ref(false);
const expansion = ref<Record<string, boolean>>({});
const fullOutput = ref<Record<string, boolean>>({});
const previewChars = 12000;
type BoardFilter = "all" | "running" | "attention" | "done";
const boardFilter = ref<BoardFilter>("all");
const filters = computed(() => {
  const stats = team.activeStats;
  return [
    { key: "all", label: "全部", count: stats.total },
    { key: "running", label: "运行中", count: stats.running },
    { key: "attention", label: "需处理", count: stats.failed + stats.cancelled },
    { key: "done", label: "已完成", count: stats.done },
  ] as const;
});
const visibleTasks = computed(() => (team.active?.tasks ?? [])
  .map((task, index) => ({ task, position: index + 1 }))
  .filter(({ task }) => {
    if (boardFilter.value === "all") return true;
    if (boardFilter.value === "attention") return task.status === "failed" || task.status === "cancelled";
    return task.status === boardFilter.value;
  }));
watch(() => team.active?.id, () => {
  boardFilter.value = "all";
  expansion.value = {};
  fullOutput.value = {};
});

onMounted(() => {
  void team.init();
});

function onSelectTeam(e: Event) {
  const id = (e.target as HTMLSelectElement).value;
  team.selectTeam(id);
}

async function onRefreshClis() {
  await team.refreshClis();
  const ready = team.clis.filter((c) => c.found).length;
  ui.notify(`已扫描本机 CLI（${ready} 个可用）`, "info");
}

function setMode(mode: "parallel" | "sequential") {
  if (!team.active) return;
  team.active.mode = mode;
  team.schedulePersist();
}

function onMemberCliChange(task: TeamTaskDoc, e: Event) {
  const cliId = (e.target as HTMLSelectElement).value;
  team.setMemberCli(task, cliId);
}

async function onAiPlan() {
  if (!team.active) return;
  planning.value = true;
  try {
    const r = await team.aiPlanTasks(team.active.goal);
    ui.notify(r.msg, r.ok ? "success" : "error");
  } finally {
    planning.value = false;
  }
}

async function onRequestLaunch() {
  if (!team.active) return;
  const r = await team.requestLaunch(team.active.id);
  if (!r.ok && r.msg) ui.notify(r.msg, "error");
}

async function confirmStopTeam(teamId: string) {
  const ok = await ui.confirm("确定停止当前团队全部正在执行的成员任务？", {
    title: "确认停止团队任务",
    danger: true,
    confirmText: "全部停止",
  });
  if (!ok) return;
  await team.stopTeam(teamId);
  ui.notify("已停止全部团队任务", "info");
}

async function confirmStopTask(teamId: string, task: TeamTaskDoc) {
  const ok = await ui.confirm(`确定停止成员「${task.role}」当前正在执行的任务？`, {
    title: "确认停止任务",
    danger: true,
    confirmText: "停止",
  });
  if (!ok) return;
  await team.stopTask(teamId, task.id);
  ui.notify(`已停止「${task.role}」`, "info");
}

function isExpanded(task: TeamTaskDoc) {
  return expansion.value[task.id] ?? (task.status === "running" || task.status === "failed");
}
function toggleExpand(task: TeamTaskDoc) {
  expansion.value[task.id] = !isExpanded(task);
}

function onSummarize() {
  if (!team.active) return;
  const prompt = team.buildSummaryPrompt(team.active.id);
  if (prompt) emit("summarize", prompt);
}

async function copyReport() {
  if (!team.active) return;
  const text = team.buildSummaryPrompt(team.active.id);
  await navigator.clipboard.writeText(text);
  ui.notify("已复制团队任务报告", "success");
}

async function copyOutput(text: string) {
  await navigator.clipboard.writeText(text);
  ui.notify("已复制成员输出", "success");
}

function doneCount(r: TeamRunDoc): number {
  return r.tasks.filter((t) => t.status === "done").length;
}

function statusIconText(s: TeamRunDoc["status"]): string {
  if (s === "done") return "[完成]";
  if (s === "running") return "[进行]";
  if (s === "failed" || s === "partial") return "[异常]";
  if (s === "cancelled") return "[中止]";
  return "[草稿]";
}

function statusLabel(s: TeamRunDoc["status"]): string {
  return (
    {
      draft: "草稿",
      running: "调度中",
      done: "全部完成",
      partial: "部分完成",
      failed: "执行失败",
      cancelled: "已中止",
    }[s] ?? s
  );
}

function taskStatusLabel(s: TeamTaskDoc["status"]): string {
  return (
    {
      pending: "待执行",
      running: "执行中",
      done: "已完成",
      failed: "失败",
      cancelled: "已中止",
    }[s] ?? s
  );
}

function fmtDuration(ms: number): string {
  if (ms < 1000) return `${ms}ms`;
  return `${(ms / 1000).toFixed(1)}s`;
}
</script>

<style scoped>
.tm-wrap {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.tm-bar {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 6px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.tm-select {
  flex: 1;
  min-width: 0;
  height: 28px;
  font-size: var(--font-ui-size);
}
.tm-ibtn {
  width: 26px;
  height: 26px;
  border-radius: var(--radius-s);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  flex-shrink: 0;
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.tm-ibtn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.tm-ibtn.tm-danger:hover {
  color: var(--text-error);
}
.tm-ibtn:active {
  transform: scale(0.92);
}
.tm-cli-strip {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 5px;
  padding: 6px 8px;
  border-bottom: 1px solid var(--background-modifier-border);
  background: var(--background-primary-alt);
  font-size: var(--font-ui-smaller);
  flex-shrink: 0;
}
.tm-cli-lbl {
  color: var(--text-faint);
}
.tm-cli-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 7px;
  border-radius: var(--radius-s);
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  color: var(--text-faint);
}
.tm-cli-pill.is-ready {
  color: var(--text-normal);
}
.tm-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--text-faint);
  opacity: 0.45;
}
.tm-dot.is-on {
  background: var(--text-success);
  opacity: 1;
}
.tm-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 8px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.tm-sec {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.tm-sec-hd {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: var(--font-ui-size);
  color: var(--text-muted);
  font-weight: 600;
}
.tm-mode-seg {
  display: inline-flex;
  gap: 2px;
  padding: 2px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
}
.tm-mode-btn {
  height: 24px;
  padding: 0 8px;
  border-radius: 3px;
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.tm-mode-btn.is-on {
  background: var(--interactive-accent-hover-alt);
  color: var(--text-accent);
  font-weight: 600;
}
.tm-mode-btn:active {
  transform: scale(0.96);
}
.tm-goal,
.tm-prompt-in {
  width: 100%;
  resize: vertical;
  padding: 7px 9px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-normal);
  font-size: var(--font-ui-size);
  line-height: 1.55;
  user-select: text;
}
.tm-goal:focus,
.tm-prompt-in:focus,
.tm-role-in:focus {
  border-color: var(--interactive-accent);
}
.tm-presets {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}
.tm-chip {
  height: 26px;
  padding: 0 8px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  display: inline-flex;
  align-items: center;
  gap: 4px;
  transition: border-color var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.tm-chip:hover:not(:disabled) {
  border-color: var(--interactive-accent);
  color: var(--text-normal);
}
.tm-chip.is-ai {
  border-color: var(--interactive-accent);
  color: var(--text-accent);
}
.tm-chip:disabled {
  opacity: 0.45;
  pointer-events: none;
}
.tm-chip:active {
  transform: scale(0.96);
}
.tm-members {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.tm-mcard {
  padding: 8px;
  border-radius: var(--radius-m);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary-alt);
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.tm-mcard-top {
  display: flex;
  align-items: center;
  gap: 6px;
}
.tm-mstep {
  width: 20px;
  height: 20px;
  border-radius: 50%;
  background: var(--interactive-accent-hover-alt);
  color: var(--text-accent);
  font-size: var(--font-ui-smaller);
  font-weight: 700;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}
.tm-role-in {
  flex: 1;
  min-width: 0;
  height: 28px;
  padding: 0 8px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-normal);
  font-size: var(--font-ui-size);
  font-weight: 600;
}
.tm-cli-sel {
  max-width: 136px;
  height: 28px;
  font-size: var(--font-ui-smaller);
  padding: 0 6px;
}
.tm-rm-btn {
  width: 22px;
  height: 22px;
  border-radius: var(--radius-s);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-faint);
  transition: color var(--anim-hover), background var(--anim-hover), transform var(--anim-press);
}
.tm-rm-btn:hover {
  color: var(--text-error);
  background: var(--background-modifier-hover);
}
.tm-rm-btn:active {
  transform: scale(0.92);
}
.tm-add-btn {
  height: 30px;
  border-radius: var(--radius-s);
  border: 1px dashed var(--background-modifier-border);
  color: var(--text-muted);
  font-size: var(--font-ui-size);
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  transition: border-color var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.tm-add-btn:hover {
  border-color: var(--interactive-accent);
  color: var(--text-normal);
}
.tm-add-btn:active {
  transform: scale(0.98);
}
.tm-confirm {
  padding: 10px;
  border-radius: var(--radius-m);
  border: 1px solid var(--interactive-accent);
  background: var(--background-primary);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.tm-confirm-hd {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--text-warning);
  font-size: var(--font-ui-size);
  font-weight: 600;
}
.tm-confirm-list {
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.tm-confirm-row {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 5px 8px;
  border-radius: var(--radius-s);
  background: var(--background-secondary);
}
.tm-c-role {
  font-size: var(--font-ui-smaller);
  font-weight: 600;
  color: var(--text-normal);
}
.tm-c-cmd {
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tm-confirm-ops,
.tm-launch-bar {
  display: flex;
  align-items: center;
  gap: 6px;
}
.tm-launch-btn {
  flex: 1;
}

/* ---- 进度与完成情况看板 ---- */
.tm-summary {
  padding: 10px;
  border-radius: var(--radius-m);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  display: flex;
  flex-direction: column;
  gap: 7px;
}
.tm-sum-top {
  display: flex;
  align-items: center;
  gap: 6px;
}
.tm-sum-title {
  flex: 1;
  min-width: 0;
  font-weight: 600;
  font-size: var(--font-ui-size);
  color: var(--text-normal);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tm-tag-mode {
  padding: 1px 6px;
  border-radius: var(--radius-s);
  background: var(--background-modifier-hover);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  flex-shrink: 0;
}
.tm-st-badge {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 7px;
  border-radius: var(--radius-s);
  font-size: var(--font-ui-smaller);
  font-weight: 600;
  flex-shrink: 0;
  background: var(--background-modifier-hover);
  color: var(--text-muted);
}
.tm-st-badge.st-running {
  background: var(--interactive-accent-hover-alt);
  color: var(--text-accent);
}
.tm-st-badge.st-done {
  color: var(--text-success);
}
.tm-st-badge.st-failed,
.tm-st-badge.st-partial {
  color: var(--text-warning);
}
.tm-progress-track {
  height: 5px;
  border-radius: 3px;
  background: var(--background-modifier-border);
  overflow: hidden;
}
.tm-progress-fill {
  height: 100%;
  width: 100%;
  transform-origin: left center;
  background: var(--interactive-accent);
  transition: transform var(--anim-enter);
}
.tm-progress-fill.st-done {
  background: var(--text-success);
}
.tm-progress-fill.st-failed {
  background: var(--text-error);
}
.tm-sum-meta {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
}
.tm-sum-meta .is-err {
  color: var(--text-error);
}
.tm-ms {
  margin-left: auto;
  font-family: var(--font-mono);
  color: var(--text-faint);
}
.tm-sum-ops {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}

/* 右栏宽度有限，筛选与任务清单各占一行。 */
.tm-board-filters { display: flex; flex-wrap: wrap; gap: 2px; border-bottom: 1px solid var(--background-modifier-border); }
.tm-board-filters button {
  padding: 5px 4px;
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  transition: transform var(--anim-press);
}
.tm-board-filters button[aria-pressed="true"] { color: var(--text-normal); box-shadow: inset 0 -2px var(--interactive-accent); }
.tm-board-filters span { font-variant-numeric: tabular-nums; }
.tm-empty { padding: 10px 4px; color: var(--text-muted); }
.tm-tcard-head[aria-expanded="true"] .tm-chev { transform: rotate(90deg); }
.tm-board-filters button:focus-visible, .tm-tcard-head:focus-visible { outline-offset: -2px; }
@media (hover: hover) {
  .tm-board-filters button:active, .tm-tcard-head:active { transform: scale(0.96); }
}

.tm-task-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.tm-tcard {
  border-left: 2px solid var(--background-modifier-border);
  border-bottom: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  overflow: hidden;
}
.tm-tcard.st-running { border-left-color: var(--interactive-accent); }
.tm-tcard.st-failed { border-left-color: var(--text-error); }
.tm-tcard.st-done { border-left-color: var(--text-success); }
.tm-tcard-head {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 9px;
  text-align: left;
  transition: transform var(--anim-press);
}
.tm-tcard-head:hover {
  background: var(--background-modifier-hover);
}
.tm-trole {
  font-weight: 600;
  font-size: var(--font-ui-size);
  color: var(--text-normal);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tm-tcli {
  padding: 1px 6px;
  border-radius: var(--radius-s);
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  flex-shrink: 0;
}
.tm-tstat {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-size: var(--font-ui-smaller);
  font-weight: 600;
  color: var(--text-faint);
  flex-shrink: 0;
}
.tm-tstat.st-running {
  color: var(--text-accent);
}
.tm-tstat.st-done {
  color: var(--text-success);
}
.tm-tstat.st-failed {
  color: var(--text-error);
}
.tm-tdur {
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
  flex-shrink: 0;
}
.tm-chev {
  transition: transform var(--anim-enter);
  color: var(--text-faint);
  flex-shrink: 0;
}
.tm-tsub {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 9px 7px;
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
}
.tm-tsub-txt {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tm-mini-op {
  padding: 2px 7px;
  border-radius: var(--radius-s);
  background: var(--background-modifier-hover);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  flex-shrink: 0;
  transition: color var(--anim-hover), background var(--anim-hover), transform var(--anim-press);
}
.tm-mini-op:hover {
  color: var(--text-normal);
  background: var(--background-modifier-active-hover);
}
.tm-mini-op.is-err:hover {
  color: var(--text-error);
}
.tm-mini-op:active {
  transform: scale(0.94);
}
.tm-tbody {
  border-top: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
  padding: 7px 9px;
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.tm-tcmd {
  display: flex;
  align-items: center;
  gap: 6px;
}
.tm-tcmd code {
  flex: 1;
  min-width: 0;
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tm-copy-out {
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  padding: 1px 6px;
  border-radius: var(--radius-s);
  flex-shrink: 0;
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.tm-copy-out:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.tm-copy-out:active {
  transform: scale(0.95);
}
.tm-terr {
  font-size: var(--font-ui-smaller);
  color: var(--text-error);
  white-space: pre-wrap;
}
.tm-tlog {
  max-height: 200px;
  overflow-y: auto;
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  line-height: 1.5;
  color: var(--text-normal);
  white-space: pre-wrap;
  word-break: break-word;
  user-select: text;
}
/* 三点脉冲（遵循 AGENTS.md：执行中用三点脉冲，不用旋转 spinner） */
.tm-dots {
  display: inline-flex;
  gap: 2px;
  align-items: center;
}
.tm-dots i {
  width: 3px;
  height: 3px;
  border-radius: 50%;
  background: currentColor;
  animation: tm-pulse var(--anim-loop) infinite;
}
.tm-dots i:nth-child(2) {
  animation-delay: 0.15s;
}
.tm-dots i:nth-child(3) {
  animation-delay: 0.3s;
}
@keyframes tm-pulse {
  0%,
  60%,
  100% {
    opacity: 0.25;
  }
  30% {
    opacity: 1;
  }
}
@media (hover: none) {
  .tm-ibtn:active,
  .tm-mode-btn:active,
  .tm-chip:active,
  .tm-rm-btn:active,
  .tm-add-btn:active,
  .tm-mini-op:active,
  .tm-copy-out:active {
    transform: none;
  }
}
</style>
