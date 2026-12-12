<template>
  <Teleport to="body">
    <div class="aq-backdrop" @mousedown="emit('close')">
      <div class="aq-pop" :style="posStyle" @mousedown.stop>
        <div v-if="agent.localEngine" class="aq-sec-hd">
          <span>当前对话 · {{ agent.localEngine.name }}</span>
          <button class="aq-link" @click="agent.localEngine = null">切回模型接口</button>
        </div>
        <!-- 1. 当前档案模型直接切换（支持列表点选、拉取远端模型与手输模型名） -->
        <div class="aq-sec">
          <div class="aq-sec-hd">
            <span class="aq-sec-title">
              {{ settings.data.local_llm_enabled ? "本地模型切换" : `当前模型 · ${activeProfileName}` }}
            </span>
            <div class="aq-hd-ops">
              <button
                v-if="!settings.data.local_llm_enabled"
                class="aq-icon-btn"
                title="从当前接口拉取可用模型列表"
                :disabled="fetchingModels"
                @click="fetchModels"
              >
                <Icon name="refresh-cw" :size="11" />
              </button>
              <button class="aq-link" @click="openAiSettings">配置</button>
            </div>
          </div>

          <!-- 筛选 / 自定义模型名输入 -->
          <div class="aq-model-input-row">
            <input
              v-model="modelInput"
              type="text"
              class="aq-model-input"
              :placeholder="settings.data.local_llm_enabled ? '输入本地模型名，回车应用…' : '搜索或输入自定义模型名，回车切换…'"
              @keydown.enter.prevent="applyCustomModel"
            />
            <button
              class="aq-apply-btn"
              :disabled="!modelInput.trim()"
              title="应用输入的模型名称"
              @click="applyCustomModel"
            >
              切换
            </button>
          </div>
          <div v-if="fetchMsg" class="aq-msg" :class="{ 'is-err': fetchErr }">{{ fetchMsg }}</div>

          <!-- 快捷模型列表 -->
          <div class="aq-model-chips">
            <button
              v-for="m in filteredModels"
              :key="m"
              class="aq-mchip"
              :class="{ 'is-on': !agent.localEngine && m === currentModelName }"
              :title="m"
              @click="pickModel(m)"
            >
              <span class="aq-mchip-txt">{{ m }}</span>
              <Icon v-if="!agent.localEngine && m === currentModelName" name="check" :size="10" class="aq-chk" />
            </button>
          </div>
        </div>

        <div class="aq-sep" />

        <!-- 2. 接口档案切换（含 CC Switch / 本机导入的多套档案与本地模型） -->
        <div class="aq-sec">
          <div class="aq-sec-hd">
            <span>接口档案（{{ profiles.length }}）</span>
          </div>
          <div class="aq-list aq-prof-list">
            <button
              v-for="p in profiles"
              :key="p.id"
              class="aq-row"
              :class="{ 'is-on': !agent.localEngine && !settings.data.local_llm_enabled && isActiveProfile(p) }"
              @click="pickProfile(p)"
            >
              <span class="aq-badge" :class="p.provider === 'anthropic' ? 'is-a' : 'is-o'">
                {{ p.provider === "anthropic" ? "A" : "O" }}
              </span>
              <span class="aq-main">
                <span class="aq-name">{{ p.name }}</span>
                <span class="aq-sub">{{ p.model || "未设模型" }}</span>
              </span>
              <span v-if="!p.api_key" class="aq-tag-warn">未填 Key</span>
              <Icon
                v-else-if="!agent.localEngine && !settings.data.local_llm_enabled && isActiveProfile(p)"
                name="check"
                :size="12"
                class="aq-chk"
              />
            </button>
            <button
              class="aq-row"
              :class="{ 'is-on': !agent.localEngine && settings.data.local_llm_enabled }"
              @click="toggleLocal"
            >
              <span class="aq-badge is-l">L</span>
              <span class="aq-main">
                <span class="aq-name">本地模型（Ollama / 兼容）</span>
                <span class="aq-sub">{{ settings.data.local_llm_model || settings.data.local_llm_base }}</span>
              </span>
              <Icon v-if="!agent.localEngine && settings.data.local_llm_enabled" name="check" :size="12" class="aq-chk" />
            </button>
          </div>
        </div>

        <div class="aq-sep" />


        <div class="aq-sec">
          <div class="aq-sec-hd">
            <span>本机 CLI / ACP 对话</span>
            <button class="aq-icon-btn" title="重新扫描本机 CLI" :disabled="scanning" @click="scanClis">
              <Icon name="refresh-cw" :size="11" />
            </button>
          </div>
          <div v-if="scanning && clis.length === 0" class="aq-empty">正在探测本机 AI CLI…</div>
          <div v-else class="aq-list">
            <div v-for="c in clis" :key="c.id" class="aq-cli-row">
              <button
                class="aq-row aq-cli-main"
                :class="{ 'is-on': agent.localEngine?.id === c.id }"
                :disabled="!c.found"
                :title="c.found ? `在此对话使用 ${c.command}（${c.path}）` : `未检测到 ${c.command}`"
                @click="chooseEngine(c)"
              >
                <span class="aq-dot" :class="{ 'is-ready': c.found }" />
                <span class="aq-main">
                  <span class="aq-name">{{ c.name }}{{ c.acp ? " · ACP" : "" }}</span>
                  <span class="aq-sub">{{ c.found ? c.command : c.install_hint || "未安装" }}</span>
                </span>
              </button>
              <button v-if="c.found && !c.acp" class="aq-mini" @click="launchCli(c, false)">终端</button>
              <button
                v-if="c.found && !c.acp && ctxHint"
                class="aq-mini"
                :title="`启动 ${c.name} 并把当前文件位置（${ctxHint}）复制到剪贴板`"
                @click="launchCli(c, true)"
              >
                带上下文
              </button>
              <button
                v-else-if="!c.found && c.install_hint"
                class="aq-mini"
                title="复制安装命令"
                @click="copyInstall(c.install_hint)"
              >
                安装命令
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import Icon from "../common/Icon.vue";
import { api } from "../../ipc/tauri";
import { useSettingsStore } from "../../stores/settings";
import { useUiStore } from "../../stores/ui";
import { useEditorStore } from "../../stores/editor";
import { useAgentStore } from "../../stores/agent";
import type { AiCliStatus, AiProfile } from "../../types";

const props = defineProps<{ anchor?: HTMLElement }>();
const emit = defineEmits<{ close: [] }>();

const settings = useSettingsStore();
const ui = useUiStore();
const editor = useEditorStore();
const agent = useAgentStore();

const clis = ref<AiCliStatus[]>([]);
const scanning = ref(false);
const modelInput = ref("");
const remoteModels = ref<string[]>([]);
const fetchingModels = ref(false);
const fetchMsg = ref("");
const fetchErr = ref(false);

const posStyle = computed(() => {
  const r = props.anchor?.getBoundingClientRect();
  if (!r) return { right: "12px", top: "76px" };
  const top = Math.min(r.bottom + 4, Math.max(40, window.innerHeight - 530));
  const right = Math.max(8, window.innerWidth - r.right);
  return { top: `${Math.max(40, top)}px`, right: `${right}px` };
});

/** 展示列表：若用户已保存多套档案直接用；否则基于当前 OA 配置合成默认 OpenAI + Anthropic 双槽 */
const profiles = computed<AiProfile[]>(() => {
  if (settings.data.ai_profiles && settings.data.ai_profiles.length > 0) {
    return settings.data.ai_profiles;
  }
  const curIsAnth = settings.data.ai_provider === "anthropic";
  return [
    {
      id: "openai-default",
      name: "OpenAI",
      provider: "openai",
      base_url: curIsAnth ? "https://api.openai.com/v1" : settings.data.ai_base_url,
      api_key: curIsAnth ? "" : settings.data.ai_api_key,
      model: curIsAnth ? "gpt-4o" : settings.data.ai_model,
    },
    {
      id: "anthropic-default",
      name: "Anthropic",
      provider: "anthropic",
      base_url: curIsAnth ? settings.data.ai_base_url : "https://api.anthropic.com",
      api_key: curIsAnth ? settings.data.ai_api_key : "",
      model: curIsAnth ? settings.data.ai_model : "claude-sonnet-4-20250514",
    },
  ];
});

const activeProfile = computed<AiProfile | undefined>(() =>
  profiles.value.find((p) => isActiveProfile(p)),
);

const activeProfileName = computed(() => activeProfile.value?.name || "当前接口");

const currentModelName = computed(() =>
  settings.data.local_llm_enabled
    ? settings.data.local_llm_model || "qwen2.5-coder:7b"
    : settings.data.ai_model || "",
);

function providerPresets(baseUrl: string, provider: string): string[] {
  const b = (baseUrl || "").toLowerCase();
  if (b.includes("bigmodel.cn")) {
    return ["glm-5.3", "glm-5.3-flash", "glm-4.7", "glm-4.6", "glm-4.5-air"];
  }
  if (b.includes("deepseek.com")) {
    return ["deepseek-chat", "deepseek-reasoner"];
  }
  if (b.includes("openrouter.ai")) {
    return ["anthropic/claude-sonnet-4", "openai/gpt-4o", "deepseek/deepseek-r1", "google/gemini-2.5-pro"];
  }
  if (b.includes("minimaxi") || b.includes("minimax")) {
    return ["MiniMax-M2.5", "MiniMax-M2.1", "MiniMax-Text-01"];
  }
  if (provider === "anthropic") {
    return ["claude-sonnet-4-20250514", "claude-opus-4-20250514", "claude-3-7-sonnet-latest", "claude-3-5-haiku-latest"];
  }
  return ["gpt-4o", "gpt-4o-mini", "gpt-4.1", "o3-mini"];
}

const modelCandidates = computed<string[]>(() => {
  if (settings.data.local_llm_enabled) {
    return Array.from(
      new Set(
        [
          settings.data.local_llm_model,
          ...remoteModels.value,
          "qwen2.5-coder:7b",
          "qwen2.5-coder:14b",
          "deepseek-r1:8b",
        ].filter(Boolean),
      ),
    );
  }
  const p = activeProfile.value;
  const presets = providerPresets(
    p?.base_url || settings.data.ai_base_url,
    p?.provider || settings.data.ai_provider,
  );
  return Array.from(
    new Set(
      [
        settings.data.ai_model,
        ...(p?.models ?? []),
        ...remoteModels.value,
        ...presets,
      ].filter(Boolean),
    ),
  );
});

const filteredModels = computed(() => {
  const q = modelInput.value.trim().toLowerCase();
  if (!q) return modelCandidates.value.slice(0, 20);
  return modelCandidates.value.filter((m) => m.toLowerCase().includes(q)).slice(0, 20);
});

const ctxHint = computed(() => {
  const sel = agent.contextSelection;
  if (sel) return `${sel.path}:${sel.from + 1}-${sel.to + 1}`;
  return editor.activePath || "";
});

function isActiveProfile(p: AiProfile): boolean {
  if (settings.data.active_ai_profile) return settings.data.active_ai_profile === p.id;
  return (
    settings.data.ai_provider === p.provider &&
    settings.data.ai_base_url === p.base_url &&
    settings.data.ai_model === p.model
  );
}

async function pickModel(model: string) {
  const m = model.trim();
  if (!m) return;
  agent.localEngine = null;
  if (settings.data.local_llm_enabled) {
    settings.data.local_llm_model = m;
    await settings.persist();
    ui.notify(`本地模型已切换为 ${m}`, "success");
    emit("close");
    return;
  }
  settings.data.ai_model = m;
  const hit = settings.data.ai_profiles?.find((p) => isActiveProfile(p));
  if (hit) {
    hit.model = m;
    const merged = Array.from(new Set([m, ...(hit.models ?? [])])).slice(0, 40);
    hit.models = merged;
  }
  await settings.persist();
  ui.notify(`已切换模型：${m}`, "success");
  emit("close");
}

function applyCustomModel() {
  const raw = modelInput.value.trim();
  if (!raw) return;
  void pickModel(raw);
}

async function fetchModels() {
  fetchingModels.value = true;
  fetchMsg.value = "";
  fetchErr.value = false;
  try {
    const list = await api.aiListModels(
      settings.data.ai_provider,
      settings.data.ai_base_url,
      settings.data.ai_api_key,
    );
    remoteModels.value = list;
    const hit = settings.data.ai_profiles?.find((p) => isActiveProfile(p));
    if (hit && list.length) {
      hit.models = Array.from(new Set([hit.model, ...list].filter(Boolean))).slice(0, 40);
      await settings.persist();
    }
    fetchMsg.value = list.length ? `已拉取 ${list.length} 个模型` : "接口未返回模型列表，可手动输入模型名";
  } catch (e) {
    fetchErr.value = true;
    fetchMsg.value = String(e);
  } finally {
    fetchingModels.value = false;
  }
}

async function pickProfile(p: AiProfile) {
  if (!p.api_key) {
    openAiSettings();
    return;
  }
  agent.localEngine = null;
  settings.data.local_llm_enabled = false;
  settings.data.active_ai_profile = p.id;
  settings.data.ai_provider = p.provider;
  settings.data.ai_base_url = p.base_url;
  settings.data.ai_api_key = p.api_key;
  settings.data.ai_model = p.model;
  remoteModels.value = [];
  fetchMsg.value = "";
  await settings.persist();
  ui.notify(`已切换到 ${p.name}（${p.model}）`, "success");
  emit("close");
}

async function toggleLocal() {
  settings.data.local_llm_enabled = !!agent.localEngine || !settings.data.local_llm_enabled;
  agent.localEngine = null;
  await settings.persist();
  ui.notify(
    settings.data.local_llm_enabled
      ? `已切换本地模型（${settings.data.local_llm_model || settings.data.local_llm_base}）`
      : `已切回云端接口（${settings.data.ai_model}）`,
    "info",
  );
  emit("close");
}

async function scanClis() {
  scanning.value = true;
  try {
    clis.value = await api.aiCliDetect();
  } catch {
    clis.value = [];
  } finally {
    scanning.value = false;
  }
}

function chooseEngine(c: AiCliStatus) {
  agent.localEngine = { id: c.id, name: c.name, acp: c.acp };
  emit("close");
}

function launchCli(c: AiCliStatus, withContext: boolean) {
  const fullCmd = c.args ? `${c.command} ${c.args}` : c.command;
  if (withContext && ctxHint.value) {
    const sel = agent.contextSelection;
    const clip = sel
      ? `请结合文件 ${sel.path}（第 ${sel.from + 1}-${sel.to + 1} 行）协助处理：\n\`\`\`\n${sel.text.slice(0, 2000)}\n\`\`\``
      : `当前关注文件：${ctxHint.value}`;
    void navigator.clipboard.writeText(clip).catch(() => undefined);
    ui.notify(`正在终端启动 ${c.name}，当前文件上下文已复制可随时粘贴`, "success");
  } else {
    ui.notify(`正在底部终端启动 ${c.name}`, "info");
  }
  window.dispatchEvent(new CustomEvent("emd-terminal-run", { detail: fullCmd }));
  emit("close");
}

function copyInstall(cmd: string) {
  void navigator.clipboard.writeText(cmd).then(() => {
    ui.notify(`已复制安装命令：${cmd}`, "success");
  });
}

function openAiSettings() {
  emit("close");
  ui.openSettings("ai");
}

onMounted(() => {
  void scanClis();
});
</script>

<style scoped>
.aq-backdrop {
  position: fixed;
  inset: 0;
  z-index: 900;
}
.aq-pop {
  position: fixed;
  width: 316px;
  max-height: min(520px, calc(100vh - 60px));
  overflow-y: auto;
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-l);
  box-shadow: var(--shadow-l2);
  padding: 6px;
  animation: aq-in var(--anim-enter);
}
@keyframes aq-in {
  from {
    opacity: 0;
    transform: translateY(-4px);
  }
}
.aq-sec {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.aq-sec-hd {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 3px 6px;
  font-size: var(--font-ui-smaller);
  font-weight: 600;
  color: var(--text-faint);
}
.aq-sec-title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.aq-hd-ops {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}
.aq-model-input-row {
  display: flex;
  gap: 4px;
  padding: 0 4px;
}
.aq-model-input {
  flex: 1;
  min-width: 0;
  height: 25px;
  padding: 0 7px;
  font-size: var(--font-ui-smaller);
  font-family: var(--font-mono);
}
.aq-apply-btn {
  height: 25px;
  padding: 0 8px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-normal);
  font-size: var(--font-ui-smaller);
  flex-shrink: 0;
  transition: background var(--anim-hover), border-color var(--anim-hover), transform var(--anim-press);
}
.aq-apply-btn:hover:not(:disabled) {
  border-color: var(--interactive-accent);
  color: var(--interactive-accent);
}
.aq-apply-btn:active:not(:disabled) {
  transform: scale(0.95);
}
.aq-apply-btn:disabled {
  opacity: 0.45;
}
.aq-msg {
  padding: 2px 6px;
  font-size: 11px;
  color: var(--text-success);
}
.aq-msg.is-err {
  color: var(--text-error);
}
.aq-model-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  padding: 2px 4px 4px;
  max-height: 116px;
  overflow-y: auto;
}
.aq-mchip {
  max-width: 100%;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 22px;
  padding: 0 7px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-muted);
  font-family: var(--font-mono);
  font-size: 11px;
  transition: background var(--anim-hover), color var(--anim-hover), border-color var(--anim-hover), transform var(--anim-press);
}
.aq-mchip:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.aq-mchip.is-on {
  border-color: var(--interactive-accent);
  background: var(--interactive-accent-hover-alt);
  color: var(--text-normal);
}
.aq-mchip:active {
  transform: scale(0.96);
}
.aq-mchip-txt {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 240px;
}
.aq-link {
  font-size: var(--font-ui-smaller);
  color: var(--text-accent);
  padding: 1px 5px;
  border-radius: var(--radius-s);
  transition: background var(--anim-hover), transform var(--anim-press);
}
.aq-link:hover {
  background: var(--background-modifier-hover);
}
.aq-link:active {
  transform: scale(0.95);
}
.aq-icon-btn {
  width: 20px;
  height: 20px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
}
.aq-icon-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.aq-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.aq-prof-list {
  max-height: 150px;
  overflow-y: auto;
}
.aq-row {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 5px 8px;
  border-radius: var(--radius-s);
  text-align: left;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.aq-row:hover:not(:disabled) {
  background: var(--background-modifier-hover);
}
.aq-row:active:not(:disabled) {
  transform: scale(0.98);
}
.aq-row:disabled {
  opacity: 0.55;
  cursor: default;
}
.aq-row.is-on {
  background: var(--background-modifier-active-hover);
}
.aq-badge {
  width: 18px;
  height: 18px;
  border-radius: var(--radius-s);
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 10px;
  font-weight: 700;
  flex-shrink: 0;
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.aq-badge.is-o {
  color: var(--text-success);
}
.aq-badge.is-a {
  color: var(--text-accent);
}
.aq-badge.is-l {
  color: var(--text-warning);
}
.aq-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
}
.aq-name {
  font-size: var(--font-ui-size);
  color: var(--text-normal);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.aq-sub {
  font-size: 10px;
  color: var(--text-faint);
  font-family: var(--font-mono);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.aq-tag-warn {
  font-size: 10px;
  color: var(--text-warning);
  flex-shrink: 0;
}
.aq-chk {
  color: var(--text-accent);
  flex-shrink: 0;
}
.aq-sep {
  height: 1px;
  background: var(--background-modifier-border);
  margin: 5px 4px;
}
.aq-cli-row {
  display: flex;
  align-items: center;
  gap: 4px;
}
.aq-cli-main {
  flex: 1;
  min-width: 0;
}
.aq-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--text-faint);
  opacity: 0.45;
  flex-shrink: 0;
}
.aq-dot.is-ready {
  background: var(--text-success);
  opacity: 1;
}
.aq-mini {
  flex-shrink: 0;
  padding: 2px 6px;
  border-radius: var(--radius-s);
  font-size: 10px;
  color: var(--text-muted);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.aq-mini:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.aq-mini:active {
  transform: scale(0.95);
}
.aq-empty {
  padding: 8px;
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
  text-align: center;
}
@media (hover: none) {
  .aq-link:active,
  .aq-row:active,
  .aq-mini:active,
  .aq-mchip:active,
  .aq-apply-btn:active {
    transform: none;
  }
}
</style>
