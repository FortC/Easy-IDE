<template>
  <div class="itc-card" :class="['is-' + mode, teamDoc ? 'st-' + teamDoc.status : '']">
    <!-- 确认门模式：AI 发起 create_team 后内联在对话流中让用户确认并微调 CLI -->
    <template v-if="mode === 'confirm'">
      <div class="itc-hd">
        <Icon name="layers" :size="13" class="itc-ic" />
        <span class="itc-title">AI 建议创建多 Agent 团队</span>
        <div v-if="teamDoc" class="itc-mode-seg">
          <button
            class="itc-mbtn"
            :class="{ 'is-on': teamDoc.mode === 'parallel' }"
            @click="setMode('parallel')"
          >
            并行
          </button>
          <button
            class="itc-mbtn"
            :class="{ 'is-on': teamDoc.mode === 'sequential' }"
            @click="setMode('sequential')"
          >
            串行
          </button>
        </div>
      </div>

      <div v-if="thought" class="itc-thought">{{ thought }}</div>

      <div v-if="teamDoc" class="itc-list">
        <div v-for="(task, i) in teamDoc.tasks" :key="task.id" class="itc-plan-row">
          <div class="itc-plan-top">
            <span class="itc-step">{{ i + 1 }}</span>
            <span class="itc-role">{{ task.role }}</span>
            <select
              class="itc-cli-sel"
              :value="task.cli_id"
              @change="onCliChange(task, $event)"
            >
              <option v-for="engine in team.modelEngines" :key="engine.id" :value="engine.id">{{ engine.name }}</option>
              <option v-for="c in team.clis" :key="c.id" :value="c.id">
                {{ c.found ? "● " : "○ " }}{{ c.name }}{{ c.acp ? " · ACP" : "" }}{{ c.found ? "" : "（未安装）" }}
              </option>
            </select>
          </div>
          <div class="itc-prompt">{{ task.prompt }}</div>
          <code v-if="task.command_preview" class="itc-cmd" :title="task.command_preview">
            {{ task.command_preview }}
          </code>
        </div>
      </div>

      <div class="itc-ops">
        <button class="emd-btn emd-btn-sm" @click="openInPanel">
          <Icon name="sliders" :size="11" /> 团队面板
        </button>
        <div class="itc-ops-r">
          <button class="emd-btn emd-btn-sm" @click="emit('deny')">拒绝</button>
          <button class="emd-btn emd-btn-sm emd-btn-accent" @click="emit('approve')">
            <Icon name="play" :size="11" /> 确认启动（{{ teamDoc?.tasks.length ?? 0 }} 人）
          </button>
        </div>
      </div>
    </template>

    <!-- 实时进度与历史展示模式：直接绑定 teamStore 响应式状态 -->
    <template v-else-if="teamDoc">
      <div class="itc-hd">
        <Icon name="layers" :size="13" class="itc-ic" />
        <span class="itc-title" :title="teamDoc.goal">{{ teamDoc.title }}</span>
        <span class="itc-tag">{{ teamDoc.mode === "parallel" ? "并行" : "串行" }}</span>
        <span class="itc-st" :class="'st-' + teamDoc.status">
          <span v-if="teamDoc.status === 'running'" class="itc-dots"><i /><i /><i /></span>
          <Icon v-else-if="teamDoc.status === 'done'" name="check" :size="11" />
          <Icon v-else-if="teamDoc.status === 'failed' || teamDoc.status === 'partial'" name="alert-triangle" :size="11" />
          {{ statusLabel(teamDoc.status) }}
        </span>
      </div>

      <!-- 进度条（仅 transform: scaleX，遵守动效七条红线） -->
      <div class="itc-track">
        <div
          class="itc-fill"
          :class="'st-' + teamDoc.status"
          :style="{ transform: `scaleX(${stats.ratio})` }"
        />
      </div>

      <div class="itc-meta">
        <span>完成 {{ stats.done }}/{{ stats.total }}</span>
        <span v-if="stats.running">执行中 {{ stats.running }}</span>
        <span v-if="stats.failed" class="is-err">失败 {{ stats.failed }}</span>
        <span v-if="stats.totalMs > 0" class="itc-ms">{{ fmtMs(stats.totalMs) }}</span>
      </div>

      <div class="itc-list">
        <div
          v-for="(task, i) in teamDoc.tasks"
          :key="task.id"
          class="itc-trow"
          :class="'st-' + task.status"
        >
          <button class="itc-thead" @click="toggle(task.id)">
            <span class="itc-step">{{ i + 1 }}</span>
            <span class="itc-role">{{ task.role }}</span>
            <span class="itc-cli">{{ task.cli_name }}</span>
            <span class="itc-tst" :class="'st-' + task.status">
              <span v-if="task.status === 'running'" class="itc-dots"><i /><i /><i /></span>
              <Icon v-else-if="task.status === 'done'" name="check" :size="10" />
              <Icon v-else-if="task.status === 'failed'" name="alert-triangle" :size="10" />
              {{ taskLabel(task.status) }}
            </span>
            <span v-if="task.duration_ms != null" class="itc-tdur">{{ fmtMs(task.duration_ms) }}</span>
            <Icon :name="isOpen(task) ? 'chevron-down' : 'chevron-right'" :size="11" class="itc-chev" />
          </button>

          <div v-if="isOpen(task)" class="itc-tbody">
            <div class="itc-tbar">
              <code v-if="task.command_preview" class="itc-tcmd" :title="task.command_preview">
                {{ task.command_preview }}
              </code>
              <button
                v-if="task.status === 'running'"
                class="itc-mini is-err"
                @click.stop="confirmStopTask(teamDoc.id, task)"
              >
                停止
              </button>
              <button
                v-else
                class="itc-mini"
                @click.stop="team.retryTask(teamDoc.id, task.id)"
              >
                重试
              </button>
              <button v-if="task.output" class="itc-mini" @click.stop="copyText(task.output)">
                复制
              </button>
            </div>
            <div v-if="task.error && task.status === 'failed'" class="itc-err">{{ task.error }}</div>
            <pre class="itc-log">{{ tailOf(task.output, task.status) }}</pre>
          </div>
        </div>
      </div>

      <div class="itc-ops">
        <button class="emd-btn emd-btn-sm" @click="openInPanel">
          <Icon name="layers" :size="11" /> 团队面板
        </button>
        <div class="itc-ops-r">
          <button
            v-if="isAwaiting && teamDoc.status === 'running'"
            class="emd-btn emd-btn-sm"
            title="团队保持后台执行，不再阻塞当前对话"
            @click="emit('detach')"
          >
            后台继续
          </button>
          <button
            v-if="teamDoc.status === 'running'"
            class="emd-btn emd-btn-sm emd-btn-danger"
            @click="confirmStopTeam(teamDoc.id)"
          >
            <Icon name="square" :size="10" /> 全部停止
          </button>
          <button
            v-else-if="stats.failed > 0 || stats.cancelled > 0"
            class="emd-btn emd-btn-sm"
            @click="team.confirmLaunch(teamDoc.id, true)"
          >
            <Icon name="refresh-cw" :size="10" /> 重跑失败
          </button>
          <button
            v-if="!isAwaiting && stats.done > 0"
            class="emd-btn emd-btn-sm emd-btn-accent"
            title="让主 AI 对话重新汇总全部成员输出"
            @click="onSummarize"
          >
            <Icon name="zap" :size="10" /> 汇总
          </button>
        </div>
      </div>
    </template>

    <!-- 历史团队已被删除时的降级显示 -->
    <div v-else class="itc-missing">
      <Icon name="layers" :size="12" />
      <span>团队记录已移除（{{ teamId }}）</span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import Icon from "../common/Icon.vue";
import { useTeamStore } from "../../stores/team";
import { useUiStore } from "../../stores/ui";
import type { TeamRunDoc, TeamTaskDoc } from "../../types";

const props = withDefaults(
  defineProps<{
    teamId: string;
    mode?: "confirm" | "live";
    thought?: string;
    isAwaiting?: boolean;
  }>(),
  { mode: "live", thought: "", isAwaiting: false },
);

const emit = defineEmits<{
  approve: [];
  deny: [];
  detach: [];
  "open-team": [teamId: string];
  summarize: [prompt: string];
}>();

const team = useTeamStore();
const ui = useUiStore();
const expanded = ref<Set<string>>(new Set());

onMounted(() => {
  if (!team.loaded) void team.init();
});

const teamDoc = computed<TeamRunDoc | null>(() => team.runs.find((r) => r.id === props.teamId) ?? null);

const stats = computed(() => {
  const tasks = teamDoc.value?.tasks ?? [];
  const total = tasks.length;
  const done = tasks.filter((x) => x.status === "done").length;
  const running = tasks.filter((x) => x.status === "running").length;
  const failed = tasks.filter((x) => x.status === "failed").length;
  const cancelled = tasks.filter((x) => x.status === "cancelled").length;
  const finished = done + failed + cancelled;
  const totalMs = tasks.reduce((acc, x) => acc + (x.duration_ms ?? 0), 0);
  return { total, done, running, failed, cancelled, ratio: total > 0 ? finished / total : 0, totalMs };
});

function setMode(m: "parallel" | "sequential") {
  if (!teamDoc.value) return;
  teamDoc.value.mode = m;
  team.schedulePersist();
}

async function onCliChange(task: TeamTaskDoc, e: Event) {
  const cliId = (e.target as HTMLSelectElement).value;
  team.setMemberCli(task, cliId);
  if (teamDoc.value) {
    await team.refreshTeamPreviews(teamDoc.value.id);
  }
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

function toggle(taskId: string) {
  const next = new Set(expanded.value);
  if (next.has(taskId)) next.delete(taskId);
  else next.add(taskId);
  expanded.value = next;
}

function isOpen(task: TeamTaskDoc): boolean {
  if (expanded.value.has(task.id)) return true;
  // 正在执行中或失败时自动展示精简日志，完成后默认收起保持对话清爽
  return props.isAwaiting && (task.status === "running" || task.status === "failed");
}

function tailOf(output: string, status: TeamTaskDoc["status"]): string {
  if (!output) return status === "running" ? "等待 CLI 成员输出…" : "暂无输出";
  return output.length > 3600 ? "…（已截取末尾）\n" + output.slice(-3600) : output;
}

function openInPanel() {
  if (teamDoc.value) {
    team.selectTeam(teamDoc.value.id);
    if (props.mode === "confirm") team.editing = true;
  }
  emit("open-team", props.teamId);
}

function onSummarize() {
  if (!teamDoc.value) return;
  const p = team.buildSummaryPrompt(teamDoc.value.id);
  if (p) emit("summarize", p);
}

async function copyText(text: string) {
  await navigator.clipboard.writeText(text);
  ui.notify("已复制成员输出", "success");
}

function statusLabel(s: TeamRunDoc["status"]): string {
  return (
    {
      draft: "待启动",
      running: "调度中",
      done: "已完成",
      partial: "部分完成",
      failed: "失败",
      cancelled: "已中止",
    }[s] ?? s
  );
}

function taskLabel(s: TeamTaskDoc["status"]): string {
  return (
    {
      pending: "排队中",
      running: "运行中",
      done: "完成",
      failed: "失败",
      cancelled: "中止",
    }[s] ?? s
  );
}

function fmtMs(ms: number): string {
  return ms < 1000 ? `${ms}ms` : `${(ms / 1000).toFixed(1)}s`;
}
</script>

<style scoped>
.itc-card {
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  background: var(--background-primary);
  padding: 9px;
  display: flex;
  flex-direction: column;
  gap: 7px;
  animation: itc-in var(--dur-base) var(--anim-ease-out);
}
.itc-card.is-confirm {
  border-color: var(--interactive-accent);
}
@keyframes itc-in {
  from {
    opacity: 0;
    transform: translateY(5px);
  }
}
.itc-hd {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}
.itc-ic {
  color: var(--text-accent);
  flex-shrink: 0;
}
.itc-title {
  flex: 1;
  min-width: 0;
  font-weight: 600;
  font-size: var(--font-ui-size);
  color: var(--text-normal);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.itc-thought {
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  line-height: 1.45;
}
.itc-mode-seg {
  display: inline-flex;
  gap: 2px;
  padding: 2px;
  border-radius: var(--radius-s);
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  flex-shrink: 0;
}
.itc-mbtn {
  height: 20px;
  padding: 0 7px;
  border-radius: 3px;
  font-size: 11px;
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.itc-mbtn.is-on {
  background: var(--interactive-accent-hover-alt);
  color: var(--text-accent);
  font-weight: 600;
}
.itc-mbtn:active {
  transform: scale(0.95);
}
.itc-tag {
  padding: 1px 5px;
  border-radius: var(--radius-s);
  background: var(--background-modifier-hover);
  color: var(--text-muted);
  font-size: 10px;
  flex-shrink: 0;
}
.itc-st {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 1px 6px;
  border-radius: var(--radius-s);
  font-size: 11px;
  font-weight: 600;
  background: var(--background-modifier-hover);
  color: var(--text-muted);
  flex-shrink: 0;
}
.itc-st.st-running {
  background: var(--interactive-accent-hover-alt);
  color: var(--text-accent);
}
.itc-st.st-done {
  color: var(--text-success);
}
.itc-st.st-failed,
.itc-st.st-partial {
  color: var(--text-warning);
}
.itc-track {
  height: 4px;
  border-radius: 2px;
  background: var(--background-modifier-border);
  overflow: hidden;
}
.itc-fill {
  height: 100%;
  width: 100%;
  transform-origin: left center;
  background: var(--interactive-accent);
  transition: transform var(--dur-base) var(--anim-ease-out);
}
.itc-fill.st-done {
  background: var(--text-success);
}
.itc-fill.st-failed {
  background: var(--text-error);
}
.itc-meta {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 11px;
  color: var(--text-faint);
}
.itc-meta .is-err {
  color: var(--text-error);
}
.itc-ms {
  margin-left: auto;
  font-family: var(--font-mono);
}
.itc-list {
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.itc-plan-row {
  padding: 6px 8px;
  border-radius: var(--radius-s);
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.itc-plan-top {
  display: flex;
  align-items: center;
  gap: 6px;
}
.itc-step {
  width: 16px;
  height: 16px;
  border-radius: 50%;
  background: var(--interactive-accent-hover-alt);
  color: var(--text-accent);
  font-size: 10px;
  font-weight: 700;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}
.itc-role {
  flex: 1;
  min-width: 0;
  font-size: var(--font-ui-smaller);
  font-weight: 600;
  color: var(--text-normal);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.itc-cli-sel {
  height: 22px;
  max-width: 124px;
  font-size: 11px;
  padding: 0 5px;
}
.itc-prompt {
  font-size: 11px;
  color: var(--text-muted);
  line-height: 1.45;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.itc-cmd {
  font-family: var(--font-mono);
  font-size: 10px;
  color: var(--text-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.itc-trow {
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
  overflow: hidden;
}
.itc-trow.st-running {
  border-color: var(--interactive-accent);
}
.itc-trow.st-done {
  border-left: 2px solid var(--text-success);
}
.itc-trow.st-failed {
  border-left: 2px solid var(--text-error);
}
.itc-thead {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 5px 7px;
  text-align: left;
  transition: background var(--anim-hover);
}
.itc-thead:hover {
  background: var(--background-modifier-hover);
}
.itc-cli {
  padding: 1px 5px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  font-size: 10px;
  color: var(--text-muted);
  flex-shrink: 0;
}
.itc-tst {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  font-size: 10px;
  color: var(--text-faint);
  flex-shrink: 0;
}
.itc-tst.st-running {
  color: var(--text-accent);
}
.itc-tst.st-done {
  color: var(--text-success);
}
.itc-tst.st-failed {
  color: var(--text-error);
}
.itc-tdur {
  font-family: var(--font-mono);
  font-size: 10px;
  color: var(--text-faint);
  flex-shrink: 0;
}
.itc-chev {
  color: var(--text-faint);
  flex-shrink: 0;
}
.itc-tbody {
  border-top: 1px solid var(--background-modifier-border);
  padding: 5px 7px 7px;
  display: flex;
  flex-direction: column;
  gap: 4px;
  background: var(--background-primary);
}
.itc-tbar {
  display: flex;
  align-items: center;
  gap: 4px;
}
.itc-tcmd {
  flex: 1;
  min-width: 0;
  font-family: var(--font-mono);
  font-size: 10px;
  color: var(--text-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.itc-mini {
  padding: 1px 6px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  font-size: 10px;
  color: var(--text-muted);
  flex-shrink: 0;
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.itc-mini:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.itc-mini.is-err {
  color: var(--text-error);
}
.itc-mini:active {
  transform: scale(0.95);
}
.itc-err {
  font-size: 11px;
  color: var(--text-error);
}
.itc-log {
  max-height: 150px;
  overflow-y: auto;
  padding: 6px;
  border-radius: var(--radius-s);
  background: var(--background-secondary);
  font-family: var(--font-mono);
  font-size: 11px;
  line-height: 1.45;
  color: var(--text-muted);
  white-space: pre-wrap;
  overflow-wrap: break-word;
  margin: 0;
}
.itc-ops {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding-top: 2px;
}
.itc-ops-r {
  display: flex;
  align-items: center;
  gap: 5px;
}
.itc-missing {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
}
.itc-dots {
  display: inline-flex;
  gap: 2px;
  align-items: center;
}
.itc-dots i {
  width: 3px;
  height: 3px;
  border-radius: 50%;
  background: currentColor;
  animation: itc-pulse var(--anim-loop) infinite;
}
.itc-dots i:nth-child(2) {
  animation-delay: 0.16s;
}
.itc-dots i:nth-child(3) {
  animation-delay: 0.32s;
}
@keyframes itc-pulse {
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
  .itc-mbtn:active,
  .itc-mini:active {
    transform: none;
  }
}
</style>
