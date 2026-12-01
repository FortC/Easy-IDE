<template>
  <div class="cli-pane">
    <!-- 1. 本地自动化桥接状态与开关 -->
    <div class="cli-card">
      <div class="cli-card-head">
        <div class="cli-card-title">
          <Icon name="terminal" :size="14" />
          <span>本地 IDE 自动化桥接</span>
          <span
            v-if="info"
            class="cli-badge"
            :class="info.running ? 'is-on' : 'is-off'"
          >
            {{ info.running ? `监听中 · 127.0.0.1:${info.port}` : "已停用" }}
          </span>
        </div>
        <BaseSwitch
          :model-value="info?.enabled ?? true"
          :disabled="busy"
          aria-label="开启本地 IDE 自动化桥接"
          @update:model-value="toggleBridge"
        />
      </div>
      <p class="cli-note">
        开启后，本窗口仅在本地回环地址（<code>127.0.0.1</code>）随机端口监听，并使用 256 位随机令牌鉴权。外部 Agent 与 <code>easyide-cli</code> 可直接读取当前编辑上下文、跳行打开文件、触发热构建与运行配置；仍严格执行工作区路径边界、受保护配置禁写与危险命令硬拦截。
      </p>
      <div v-if="info?.running" class="cli-meta-row">
        <span class="cli-meta-item">进程 PID：<code>{{ info.pid }}</code></span>
        <span class="cli-meta-item" :title="info.instance_file">实例登记：<code>instances/{{ info.pid }}.json</code></span>
      </div>
    </div>

    <!-- 2. easyide-cli 命令与用户 PATH 管理 -->
    <div class="cli-sec">easyide-cli 命令行工具</div>
    <div class="cli-card">
      <div class="cli-path-row">
        <div class="cli-path-info">
          <span class="cli-path-label">可执行文件</span>
          <code class="cli-path-val" :title="info?.cli_exe_path || ''">{{ info?.cli_exe_path || "检测中…" }}</code>
        </div>
        <span
          v-if="info"
          class="cli-badge"
          :class="info.cli_found ? (info.cli_in_path ? 'is-on' : 'is-warn') : 'is-off'"
        >
          {{ !info.cli_found ? "未构建 CLI" : info.cli_in_path ? "已在 PATH" : "未注册 PATH" }}
        </span>
      </div>
      <div class="cli-ops">
        <button
          type="button"
          class="emd-btn emd-btn-sm emd-btn-accent cli-btn"
          :disabled="pathBusy || !info"
          @click="managePath(info?.cli_in_path ? 'uninstall' : 'install')"
        >
          <Icon :name="info?.cli_in_path ? 'x' : 'check'" :size="12" />
          <span>{{ info?.cli_in_path ? "从用户 PATH 移除" : "注册到用户 PATH（免管理员）" }}</span>
        </button>
        <button
          type="button"
          class="emd-btn emd-btn-sm cli-btn"
          :disabled="busy"
          @click="loadInfo"
        >
          <Icon name="refresh-cw" :size="12" />
          <span>刷新状态</span>
        </button>
      </div>
      <p v-if="info && !info.cli_found" class="cli-note">
        本地源码开发环境下，可运行 <code>npm run build:cli</code> 或 <code>cargo build --release --bin easyide-cli</code> 编译生成 CLI 二进制；发行安装包中默认随主程序同目录提供。
      </p>
    </div>

    <!-- 3. 外部 Agent MCP 直连配置 -->
    <div class="cli-sec">外部 Agent 接入（MCP Stdio）</div>
    <div class="cli-card">
      <div class="cli-card-head">
        <span class="cli-note-inline">
          适用于 Claude Code / Codex / Cursor / Antigravity 等支持 MCP 协议的外部 Agent，直接暴露 19 个代码索引、安全补丁、VCS、Maven 与 IDE 操控工具：
        </span>
        <button
          type="button"
          class="emd-btn emd-btn-sm cli-btn"
          :disabled="!info?.mcp_config_json"
          @click="copyText(info?.mcp_config_json || '', '已复制 MCP 配置 JSON')"
        >
          <Icon name="copy" :size="12" />
          <span>复制配置</span>
        </button>
      </div>
      <pre class="cli-code">{{ info?.mcp_config_json || "{\n  ...\n}" }}</pre>
    </div>

    <!-- 4. 常用自动化命令速查 -->
    <div class="cli-sec">常用自动化命令（点击复制）</div>
    <div class="cli-cmd-list">
      <button
        v-for="item in quickCommands"
        :key="item.cmd"
        type="button"
        class="cli-cmd-row"
        :title="`点击复制：${item.cmd}`"
        @click="copyText(item.cmd, '已复制命令')"
      >
        <code class="cli-cmd-code">{{ item.cmd }}</code>
        <span class="cli-cmd-desc">{{ item.desc }}</span>
        <Icon name="copy" :size="12" class="cli-cmd-copy" />
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import Icon from "../common/Icon.vue";
import BaseSwitch from "../common/BaseSwitch.vue";
import { useUiStore } from "../../stores/ui";
import { useSettingsStore } from "../../stores/settings";

interface AutomationInfo {
  enabled: boolean;
  running: boolean;
  pid: number;
  port: number;
  instance_file: string;
  cli_exe_path: string;
  cli_found: boolean;
  cli_in_path: boolean;
  mcp_config_json: string;
}

const ui = useUiStore();
const settings = useSettingsStore();
const info = ref<AutomationInfo | null>(null);
const busy = ref(false);
const pathBusy = ref(false);

const quickCommands = [
  { cmd: "easyide-cli info --json", desc: "探测项目结构、VCS、索引与活动窗口" },
  { cmd: "easyide-cli search symbols UserService --json", desc: "跨语言符号检索" },
  { cmd: "easyide-cli search text \"TODO\" --limit 50 --json", desc: "多线程并行全文搜索" },
  { cmd: "easyide-cli file patch src/App.vue --old \"A\" --new \"B\" --dry-run --json", desc: "精确补丁与 diff 预览" },
  { cmd: "easyide-cli ide context --json", desc: "读取运行中 IDE 活动文件、光标与报错" },
  { cmd: "easyide-cli ide open src/App.vue --line 42 --focus", desc: "在 IDE 中跳行打开并置顶" },
  { cmd: "easyide-cli ide hot-reload --scope auto --json", desc: "触发小锤子免重启快速热构建" },
  { cmd: "easyide-cli mcp serve", desc: "启动标准 MCP Stdio 服务端" },
  { cmd: "easyide-cli doctor --json", desc: "自检工具链、PATH 与运行实例" },
];

async function loadInfo() {
  busy.value = true;
  try {
    info.value = await invoke<AutomationInfo>("automation_info");
  } catch (e) {
    ui.notify(`读取 CLI 状态失败：${String(e)}`, "error");
  } finally {
    busy.value = false;
  }
}

async function toggleBridge(next: boolean) {
  busy.value = true;
  try {
    info.value = await invoke<AutomationInfo>("automation_set_enabled", { enabled: next });
    settings.data.automation_bridge_enabled = next;
    ui.notify(next ? "已开启本地 IDE 自动化桥接" : "已停用本地 IDE 自动化桥接", "success");
  } catch (e) {
    ui.notify(`切换自动化桥接失败：${String(e)}`, "error");
  } finally {
    busy.value = false;
  }
}

async function managePath(action: "install" | "uninstall") {
  pathBusy.value = true;
  try {
    const res = await invoke<{ in_path: boolean; message?: string }>("cli_path_manage", { action });
    await loadInfo();
    ui.notify(res.message || (res.in_path ? "已注册到用户 PATH" : "已从用户 PATH 移除"), "success");
  } catch (e) {
    ui.notify(`操作 PATH 失败：${String(e)}`, "error");
  } finally {
    pathBusy.value = false;
  }
}

async function copyText(text: string, okMsg: string) {
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    ui.notify(okMsg, "success");
  } catch (e) {
    ui.notify(`复制失败：${String(e)}`, "error");
  }
}

onMounted(() => {
  void loadInfo();
});
</script>

<style scoped>
.cli-pane {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.cli-sec {
  font-size: var(--font-ui-smaller);
  font-weight: 600;
  color: var(--text-muted);
  margin-top: var(--space-1);
}
.cli-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-3);
  border-radius: var(--radius-m);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
}
.cli-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.cli-card-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: var(--font-ui-size);
  font-weight: 600;
  color: var(--text-normal);
}
.cli-badge {
  font-size: 11px;
  font-weight: 500;
  padding: 1px 7px;
  border-radius: var(--radius-s);
  font-family: var(--font-mono);
}
.cli-badge.is-on {
  color: var(--text-success);
  background: color-mix(in srgb, var(--text-success) 12%, transparent);
}
.cli-badge.is-warn {
  color: var(--text-warning);
  background: color-mix(in srgb, var(--text-warning) 12%, transparent);
}
.cli-badge.is-off {
  color: var(--text-muted);
  background: var(--background-modifier-hover);
}
.cli-note,
.cli-note-inline {
  margin: 0;
  font-size: var(--font-ui-smaller);
  line-height: 1.55;
  color: var(--text-muted);
}
.cli-note code,
.cli-meta-item code {
  font-family: var(--font-mono);
  font-size: 11px;
  padding: 1px 4px;
  border-radius: var(--radius-s);
  background: var(--background-secondary);
  color: var(--text-normal);
}
.cli-meta-row {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-3);
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
}
.cli-path-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}
.cli-path-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}
.cli-path-label {
  font-size: 11px;
  color: var(--text-faint);
}
.cli-path-val {
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--text-normal);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.cli-ops {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex-wrap: wrap;
}
.cli-btn {
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.cli-btn:active {
  transform: scale(0.96);
}
.cli-code {
  margin: 0;
  padding: 10px 12px;
  border-radius: var(--radius-s);
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-normal);
  overflow-x: auto;
  user-select: text;
}
.cli-cmd-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.cli-cmd-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: 6px 10px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  text-align: left;
  cursor: pointer;
  transition: background var(--anim-hover), border-color var(--anim-hover), transform var(--anim-press);
}
.cli-cmd-row:hover {
  background: var(--background-modifier-hover);
  border-color: var(--text-accent);
}
.cli-cmd-row:active {
  transform: scale(0.99);
}
.cli-cmd-code {
  font-family: var(--font-mono);
  font-size: 11.5px;
  color: var(--text-accent);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  flex: 1 1 55%;
  min-width: 0;
}
.cli-cmd-desc {
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  flex: 0 1 40%;
}
.cli-cmd-copy {
  color: var(--text-faint);
  flex-shrink: 0;
}
@media (hover: none) {
  .cli-btn:active,
  .cli-cmd-row:active {
    transform: none;
  }
}
</style>
