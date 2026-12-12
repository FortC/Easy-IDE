<template>
  <div class="ai-pane">
    <!-- 1. OA 两家与兼容接口档案快配（各档案独立存 Key/URL/模型，切换互不覆盖） -->
    <div class="ai-sec-hd">
      <span class="ai-sec-title">接口档案（OpenAI / Anthropic / 兼容站）</span>
      <div class="ai-sec-ops">
        <button
          class="ai-sm-btn is-accent"
          :disabled="scanningLocal"
          title="自动扫描并导入本机 CC Switch（cc-switch.db）、Claude Code、Pi Agent、Codex 等 AI 配置"
          @click="scanLocalConfigs()"
        >
          <Icon name="download" :size="11" /> {{ scanningLocal ? "扫描中…" : "导入 CC Switch / 本地" }}
        </button>
        <button class="ai-sm-btn" :disabled="importingEnv" title="自动读取本机 OPENAI_API_KEY / ANTHROPIC_API_KEY 等环境变量" @click="importFromEnv">
          <Icon name="download" :size="11" /> 读取环境变量
        </button>
        <button class="ai-sm-btn" title="新增自定义接口档案" @click="addCustomProfile">
          <Icon name="plus" :size="11" /> 新增
        </button>
      </div>
    </div>

    <!-- CC Switch / 本机配置导入预览面板 -->
    <div v-if="localImportOpen" class="ai-imp-box">
      <div class="ai-imp-head">
        <span class="ai-imp-title">
          发现本机配置（{{ localCandidates.length }} 项）
        </span>
        <div class="ai-imp-ops">
          <button class="ai-sm-btn" title="手动选择 cc-switch.db 或 config.json / models.json" @click="pickLocalConfigFile">
            <Icon name="folder" :size="11" /> 选择文件
          </button>
          <button class="ai-sm-btn" @click="localImportOpen = false">收起</button>
        </div>
      </div>

      <div v-if="localCandidates.length" class="ai-imp-list">
        <label
          v-for="item in localCandidates"
          :key="item.id"
          class="ai-imp-row"
          :class="{ 'is-picked': selectedImportIds.has(item.id) }"
        >
          <input
            type="checkbox"
            :checked="selectedImportIds.has(item.id)"
            @change="toggleImportPick(item.id)"
          />
          <div class="ai-imp-info">
            <div class="ai-imp-top">
              <span class="ai-imp-name">{{ item.name }}</span>
              <span class="ai-imp-tag">{{ item.source }}</span>
              <span class="ai-imp-tag">{{ item.provider === "anthropic" ? "Anthropic" : "OpenAI" }}</span>
              <span v-if="item.is_current" class="ai-imp-tag is-cur">当前启用</span>
            </div>
            <div class="ai-imp-sub">
              <span>{{ item.base_url }}</span>
              <span>·</span>
              <span>{{ item.model }}</span>
              <span>·</span>
              <span>{{ maskKey(item.api_key) }}</span>
            </div>
          </div>
        </label>
      </div>
      <div v-else class="ai-imp-empty">
        未在默认路径（~/.cc-switch、~/.claude、~/.pi、~/.codex）找到含有效 Key 的配置，可点右上角「选择文件」手动导入 cc-switch.db 或 JSON。
      </div>

      <div v-if="localCandidates.length" class="ai-imp-foot">
        <button class="ai-sm-btn" @click="toggleSelectAllImports">
          {{ selectedImportIds.size === localCandidates.length ? "取消全选" : "全选" }}
        </button>
        <button
          class="emd-btn emd-btn-sm emd-btn-accent"
          :disabled="selectedImportIds.size === 0"
          @click="confirmImportLocal"
        >
          导入所选（{{ selectedImportIds.size }}）
        </button>
      </div>
    </div>

    <div class="ai-profiles">
      <button
        v-for="p in profiles"
        :key="p.id"
        class="ai-prof-chip"
        :class="{ 'is-on': activeId === p.id }"
        @click="selectProfile(p.id)"
      >
        <span class="ai-prof-dot" :class="{ 'is-ok': !!p.api_key }" />
        <span>{{ p.name }}</span>
      </button>
    </div>

    <!-- 一键快填预设模板 -->
    <div class="ai-presets">
      <span class="ai-presets-lbl">快速模板：</span>
      <button v-for="pr in QUICK_PRESETS" :key="pr.id" class="ai-preset-pill" @click="applyPreset(pr)">
        {{ pr.label }}
      </button>
    </div>

    <div v-if="envMsg" class="ai-inline-msg" :class="envErr ? 'is-err' : 'is-ok'">{{ envMsg }}</div>

    <!-- 当前档案表单 -->
    <div class="st-row">
      <label>档案名称</label>
      <input v-model="curProfile.name" type="text" placeholder="如：OpenAI 官方 / Anthropic" @change="syncAndPersist" />
      <button
        v-if="profiles.length > 2"
        class="ai-del-btn"
        title="删除当前档案"
        @click="deleteCurrentProfile"
      >
        <Icon name="trash-2" :size="12" />
      </button>
    </div>

    <div class="st-row">
      <label>{{ t("ai.protocol") }}</label>
      <div class="ai-seg">
        <button :class="{ 'is-on': curProfile.provider === 'openai' }" @click="setProtocol('openai')">
          {{ t("ai.openai") }}
        </button>
        <button :class="{ 'is-on': curProfile.provider === 'anthropic' }" @click="setProtocol('anthropic')">
          Anthropic
        </button>
      </div>
    </div>

    <div class="st-row">
      <label>{{ t("ai.base") }}</label>
      <input
        v-model="curProfile.base_url"
        type="text"
        :placeholder="curProfile.provider === 'anthropic' ? 'https://api.anthropic.com' : 'https://api.openai.com/v1'"
        @change="syncAndPersist"
      />
    </div>

    <div class="st-row">
      <label>{{ t("ai.key") }}</label>
      <input
        v-model="curProfile.api_key"
        :type="showKey ? 'text' : 'password'"
        :placeholder="curProfile.provider === 'anthropic' ? 'sk-ant-…' : 'sk-…'"
        @change="syncAndPersist"
      />
      <button class="ai-sm-btn" :title="showKey ? '隐藏 Key' : '显示 Key'" @click="showKey = !showKey">
        {{ showKey ? "隐藏" : "显示" }}
      </button>
    </div>

    <div class="st-row">
      <label>{{ t("ai.model") }}</label>
      <input
        v-model="curProfile.model"
        type="text"
        :placeholder="modelPlaceholder"
        list="ai-remote-models"
        @change="syncAndPersist"
      />
      <datalist id="ai-remote-models">
        <option v-for="m in suggestedModels" :key="m" :value="m" />
      </datalist>
      <button class="ai-sm-btn" :disabled="fetchingModels" title="从接口拉取可用模型列表" @click="fetchModels">
        <Icon name="refresh-cw" :size="11" /> {{ fetchingModels ? "拉取中" : "拉取列表" }}
      </button>
    </div>

    <!-- 快捷模型芯片（OA 常用模型 + 拉取结果） -->
    <div class="ai-model-chips">
      <button
        v-for="m in quickModelChips"
        :key="m"
        class="ai-local-chip"
        :class="{ 'is-on': curProfile.model === m }"
        @click="pickModel(m)"
      >
        {{ m }}
      </button>
    </div>

    <div class="st-row st-actions-row">
      <label>{{ t("ai.conn") }}</label>
      <button class="emd-btn" :disabled="testing" @click="test">
        <Icon name="play" :size="12" /> {{ testing ? t("ai.testing") : t("ai.test") }}
      </button>
      <span v-if="testMsg" class="ai-inline-status" :class="testOk ? 'is-ok' : 'is-err'">{{ testMsg }}</span>
    </div>
    <div class="st-row">
      <label>代码预测</label>
      <label class="ai-local-switch">
        <input v-model="settings.data.ai_code_predict" type="checkbox" @change="persist" />
        人工编写代码时启用行内幽灵预测（Tab 采纳 · Alt+\ 手动触发）
      </label>
    </div>
    <p class="st-tip">{{ t("ai.tip2") }}</p>

    <!-- 2. 内置 AI CLI 快捷接入（Claude Code / Codex / Gemini CLI / 自定义） -->
    <div class="ai-local">
      <div class="ai-local-head">
        <span class="ai-local-title">本机 CLI 与 ACP 代理</span>
        <button class="ai-sm-btn" :disabled="cliLoading" @click="refreshClis">
          <Icon name="refresh-cw" :size="11" /> {{ cliLoading ? "扫描中…" : "重新扫描" }}
        </button>
      </div>
      <p class="ai-local-tip">
        在右侧 AI 面板选择本机 CLI 或 ACP 代理直接对话，也可为团队成员分配不同引擎。ACP 使用标准输入输出，请填写已登录的代理启动命令和参数。
      </p>
      <div class="ai-cli-list">
        <div v-for="c in cliList" :key="c.id" class="ai-cli-card">
          <div class="ai-cli-item">
            <span class="ai-prof-dot" :class="{ 'is-ok': c.found }" />
            <div class="ai-cli-info">
              <span class="ai-cli-name">{{ c.name }}{{ c.acp ? " · ACP" : "" }}</span>
              <span class="ai-cli-path">{{ c.found ? c.path : c.install_hint || "未在 PATH 检测到" }}</span>
              <span class="ai-cli-tpl">调度模板：{{ c.task_template || c.command }}</span>
            </div>
            <button class="ai-sm-btn" title="自定义非交互团队调度命令模板" @click="toggleEditTpl(c)">
              {{ editingTplId === c.id ? "收起" : "模板" }}
            </button>
            <button v-if="c.found && !c.acp" class="ai-sm-btn" @click="runCliInTerm(c)">终端启动</button>
            <button v-else-if="c.install_hint" class="ai-sm-btn" @click="copyInstallCmd(c.install_hint)">复制安装</button>
            <button v-if="c.custom" class="ai-del-btn" title="移除自定义 CLI" @click="removeCustomCli(c.id)">
              <Icon name="x" :size="12" />
            </button>
          </div>
          <div v-if="editingTplId === c.id" class="ai-cli-tpl-edit">
            <input
              v-model="editingTplVal"
              type="text"
               :placeholder="c.acp ? 'ACP 启动命令和参数' : '如 claude -p 或 my-cli -p {prompt}'"
              @keydown.enter.prevent="saveCliTpl(c)"
            />
            <button class="ai-sm-btn" @click="saveCliTpl(c)">保存</button>
          </div>
        </div>
      </div>
      <div class="ai-cli-add">
        <select v-model="newProtocol" aria-label="本机接入方式">
          <option value="cli">CLI</option>
          <option value="acp">ACP stdio</option>
        </select>
        <input v-model="newCliName" type="text" placeholder="名称（如 Qwen）" />
        <input v-model="newCliCmd" type="text" placeholder="命令（如 qwen）" />
        <input v-model="newCliTpl" type="text" :placeholder="newProtocol === 'acp' ? '启动参数（可选）' : '调度模板（可选，支持 {prompt}）'" />
        <button class="emd-btn" :disabled="!newCliCmd.trim()" @click="addCustomCli">添加</button>
      </div>
    </div>

    <!-- 3. B7-B 档：本地模型端点（Ollama / llama.cpp 等 OpenAI 兼容服务） -->
    <div class="ai-local">
      <div class="ai-local-head">
        <span class="ai-local-title">{{ t("ai.localTitle") }}</span>
        <label class="ai-local-switch">
          <input v-model="settings.data.local_llm_enabled" type="checkbox" @change="onLocalToggle" />
          {{ settings.data.local_llm_enabled ? t("ai.localOn") : t("ai.localOff") }}
        </label>
      </div>
      <p class="ai-local-tip">{{ t("ai.localTip") }}</p>
      <div class="st-row">
        <label>{{ t("ai.localBase") }}</label>
        <input
          v-model="settings.data.local_llm_base"
          type="text"
          placeholder="http://localhost:11434/v1"
          @change="persist"
        />
      </div>
      <div class="st-row">
        <label>{{ t("ai.localModel") }}</label>
        <input
          v-model="settings.data.local_llm_model"
          type="text"
          :placeholder="t('ai.localModelPh')"
          list="ai-local-models"
          @change="persist"
        />
        <datalist id="ai-local-models">
          <option v-for="m in localModels" :key="m" :value="m" />
        </datalist>
      </div>
      <div class="st-row st-actions-row">
        <label>{{ t("ai.localTest") }}</label>
        <button class="emd-btn" :disabled="localTesting" @click="testLocal">
          <Icon name="play" :size="12" /> {{ localTesting ? t("ai.testing") : t("ai.test") }}
        </button>
        <span v-if="localOk" class="ai-ok">{{ t("ai.localOk") }}（{{ localElapsed }} ms）</span>
        <span v-else-if="localErr" class="ai-local-err">{{ localErr }}</span>
      </div>
      <div v-if="localModels.length" class="ai-local-list">
        <span class="ai-local-list-t">{{ tf("ai.localFound", { n: localModels.length }) }}</span>
        <button
          v-for="m in localModels"
          :key="m"
          class="ai-local-chip"
          :class="{ 'is-on': settings.data.local_llm_model === m }"
          @click="pickLocalModel(m)"
        >
          {{ m }}
        </button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import Icon from "../common/Icon.vue";
import { useSettingsStore } from "../../stores/settings";
import { useUiStore } from "../../stores/ui";
import { api } from "../../ipc/tauri";
import type { AiCliStatus, AiProfile } from "../../types";
import { t, tf } from "../../i18n";

const settings = useSettingsStore();
const ui = useUiStore();

const QUICK_PRESETS = [
  { id: "openai", label: "OpenAI 官方", provider: "openai" as const, base: "https://api.openai.com/v1", model: "gpt-4o" },
  { id: "anthropic", label: "Anthropic 官方", provider: "anthropic" as const, base: "https://api.anthropic.com", model: "claude-sonnet-4-20250514" },
  { id: "deepseek", label: "DeepSeek", provider: "openai" as const, base: "https://api.deepseek.com/v1", model: "deepseek-chat" },
  { id: "openrouter", label: "OpenRouter", provider: "openai" as const, base: "https://openrouter.ai/api/v1", model: "anthropic/claude-sonnet-4" },
];

const DEFAULT_MODELS: Record<string, string[]> = {
  openai: ["gpt-4.1", "gpt-4o", "gpt-4o-mini", "o4-mini"],
  anthropic: ["claude-sonnet-4-20250514", "claude-opus-4-20250514", "claude-3-7-sonnet-latest", "claude-3-5-haiku-latest"],
};

function ensureProfiles(): AiProfile[] {
  if (!settings.data.ai_profiles || settings.data.ai_profiles.length === 0) {
    const isAnth = settings.data.ai_provider === "anthropic";
    settings.data.ai_profiles = [
      {
        id: "openai-main",
        name: "OpenAI",
        provider: "openai",
        base_url: isAnth ? "https://api.openai.com/v1" : settings.data.ai_base_url || "https://api.openai.com/v1",
        api_key: isAnth ? "" : settings.data.ai_api_key,
        model: isAnth ? "gpt-4o" : settings.data.ai_model || "gpt-4o",
      },
      {
        id: "anthropic-main",
        name: "Anthropic",
        provider: "anthropic",
        base_url: isAnth ? settings.data.ai_base_url || "https://api.anthropic.com" : "https://api.anthropic.com",
        api_key: isAnth ? settings.data.ai_api_key : "",
        model: isAnth ? settings.data.ai_model || "claude-sonnet-4-20250514" : "claude-sonnet-4-20250514",
      },
    ];
    settings.data.active_ai_profile = isAnth ? "anthropic-main" : "openai-main";
  }
  return settings.data.ai_profiles;
}

const profiles = computed(() => ensureProfiles());
const activeId = computed(() => {
  const list = profiles.value;
  if (settings.data.active_ai_profile && list.some((p) => p.id === settings.data.active_ai_profile)) {
    return settings.data.active_ai_profile;
  }
  return list[0].id;
});
const curProfile = computed<AiProfile>(
  () => profiles.value.find((p) => p.id === activeId.value) ?? profiles.value[0],
);

const showKey = ref(false);
const testing = ref(false);
const testOk = ref(false);
const testMsg = ref("");
const fetchingModels = ref(false);
const remoteModels = ref<string[]>([]);
const importingEnv = ref(false);
const envMsg = ref("");
const envErr = ref(false);

// ---- CC Switch / 本机 AI 配置导入 ----
interface ImportedAiProfile {
  id: string;
  name: string;
  provider: string;
  base_url: string;
  api_key: string;
  model: string;
  source: string;
  is_current: boolean;
  models: string[];
}
const scanningLocal = ref(false);
const localImportOpen = ref(false);
const localCandidates = ref<ImportedAiProfile[]>([]);
const selectedImportIds = ref<Set<string>>(new Set());

function maskKey(k: string): string {
  const s = k.trim();
  if (s.length <= 10) return "••••";
  return `${s.slice(0, 6)}…${s.slice(-4)}`;
}

async function scanLocalConfigs(customPath?: string) {
  scanningLocal.value = true;
  envMsg.value = "";
  envErr.value = false;
  try {
    const list = await invoke<ImportedAiProfile[]>("ai_import_local_configs", {
      customPath: customPath ?? null,
    });
    localCandidates.value = list;
    selectedImportIds.value = new Set(list.map((x) => x.id));
    localImportOpen.value = true;
    if (list.length === 0 && customPath) {
      envErr.value = true;
      envMsg.value = "所选文件中未解析到有效的 API 配置";
    }
  } catch (e) {
    envErr.value = true;
    envMsg.value = String(e);
  } finally {
    scanningLocal.value = false;
  }
}

async function pickLocalConfigFile() {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({
      directory: false,
      title: "选择 CC Switch 数据库（cc-switch.db）或配置文件（JSON）",
      filters: [{ name: "CC Switch / JSON", extensions: ["db", "sqlite", "json"] }],
    });
    if (typeof picked === "string" && picked) {
      await scanLocalConfigs(picked);
    }
  } catch (e) {
    ui.notify(String(e), "error");
  }
}

function toggleImportPick(id: string) {
  const next = new Set(selectedImportIds.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  selectedImportIds.value = next;
}

function toggleSelectAllImports() {
  if (selectedImportIds.value.size === localCandidates.value.length) {
    selectedImportIds.value = new Set();
  } else {
    selectedImportIds.value = new Set(localCandidates.value.map((x) => x.id));
  }
}

async function confirmImportLocal() {
  const picked = localCandidates.value.filter((x) => selectedImportIds.value.has(x.id));
  if (!picked.length) return;
  const list = ensureProfiles();
  let added = 0;
  let updated = 0;
  let activateId = "";

  for (const item of picked) {
    const normBase = item.base_url.replace(/\/+$/, "").toLowerCase();
    const hit = list.find(
      (p) =>
        p.id === item.id ||
        (p.provider === item.provider &&
          p.base_url.replace(/\/+$/, "").toLowerCase() === normBase &&
          p.name.trim().toLowerCase() === item.name.trim().toLowerCase()),
    );
    if (hit) {
      hit.name = item.name;
      hit.provider = item.provider;
      hit.base_url = item.base_url;
      hit.api_key = item.api_key;
      hit.model = item.model;
      if (item.models?.length) {
        hit.models = Array.from(new Set([item.model, ...item.models].filter(Boolean)));
      }
      updated++;
      if (!activateId && item.is_current) activateId = hit.id;
    } else {
      const id = list.some((p) => p.id === item.id)
        ? `${item.id}-${Date.now().toString(36)}`
        : item.id;
      list.push({
        id,
        name: item.name,
        provider: item.provider,
        base_url: item.base_url,
        api_key: item.api_key,
        model: item.model,
        ...(item.models?.length
          ? { models: Array.from(new Set([item.model, ...item.models].filter(Boolean))) }
          : {}),
      });
      added++;
      if (!activateId && item.is_current) activateId = id;
    }
  }

  // 若当前选中档案尚未配 Key，或导入项中存在「当前启用」配置，则自动切换到该配置
  if (activateId) {
    settings.data.active_ai_profile = activateId;
  } else if (!curProfile.value.api_key && picked[0]) {
    const firstMatch = list.find((p) => p.api_key === picked[0].api_key && p.base_url === picked[0].base_url);
    if (firstMatch) settings.data.active_ai_profile = firstMatch.id;
  }

  localImportOpen.value = false;
  await syncAndPersist();
  envErr.value = false;
  envMsg.value = `已导入本地配置：新增 ${added} 项${updated ? `、更新 ${updated} 项` : ""}`;
  ui.notify(envMsg.value, "success");
}

const modelPlaceholder = computed(() =>
  curProfile.value.provider === "anthropic" ? "claude-sonnet-4-20250514" : "gpt-4o",
);

const suggestedModels = computed(() => {
  const defs = DEFAULT_MODELS[curProfile.value.provider] ?? DEFAULT_MODELS.openai;
  const saved = curProfile.value.models ?? [];
  return Array.from(new Set([...remoteModels.value, ...saved, ...defs]));
});

const quickModelChips = computed(() => suggestedModels.value.slice(0, 8));

async function syncAndPersist() {
  const p = curProfile.value;
  settings.data.active_ai_profile = p.id;
  settings.data.ai_provider = p.provider;
  settings.data.ai_base_url = p.base_url;
  settings.data.ai_api_key = p.api_key;
  settings.data.ai_model = p.model;
  testMsg.value = "";
  await settings.persist();
}

function selectProfile(id: string) {
  settings.data.active_ai_profile = id;
  remoteModels.value = [];
  testMsg.value = "";
  void syncAndPersist();
}

function addCustomProfile() {
  const id = `custom-${Date.now().toString(36)}`;
  settings.data.ai_profiles.push({
    id,
    name: `自定义 ${settings.data.ai_profiles.length + 1}`,
    provider: "openai",
    base_url: "https://api.openai.com/v1",
    api_key: "",
    model: "gpt-4o-mini",
  });
  selectProfile(id);
}

function deleteCurrentProfile() {
  if (settings.data.ai_profiles.length <= 2) return;
  const idx = settings.data.ai_profiles.findIndex((p) => p.id === activeId.value);
  if (idx < 0) return;
  settings.data.ai_profiles.splice(idx, 1);
  selectProfile(settings.data.ai_profiles[Math.max(0, idx - 1)].id);
}

function applyPreset(pr: (typeof QUICK_PRESETS)[number]) {
  const p = curProfile.value;
  p.provider = pr.provider;
  p.base_url = pr.base;
  p.model = pr.model;
  if (!p.name || p.name.startsWith("自定义")) p.name = pr.label;
  remoteModels.value = [];
  void syncAndPersist();
}

function setProtocol(proto: "openai" | "anthropic") {
  const p = curProfile.value;
  p.provider = proto;
  if (proto === "anthropic" && p.base_url.includes("openai.com")) {
    p.base_url = "https://api.anthropic.com";
    p.model = "claude-sonnet-4-20250514";
  } else if (proto === "openai" && p.base_url.includes("anthropic.com")) {
    p.base_url = "https://api.openai.com/v1";
    p.model = "gpt-4o";
  }
  remoteModels.value = [];
  void syncAndPersist();
}

function pickModel(m: string) {
  curProfile.value.model = m;
  void syncAndPersist();
}

async function importFromEnv() {
  importingEnv.value = true;
  envMsg.value = "";
  envErr.value = false;
  try {
    const hints = await api.aiEnvHints();
    const list = ensureProfiles();
    const imported: string[] = [];
    if (hints.openai_key) {
      const target = list.find((p) => p.provider === "openai") ?? list[0];
      target.api_key = hints.openai_key;
      if (hints.openai_base) target.base_url = hints.openai_base;
      imported.push("OpenAI");
    }
    if (hints.anthropic_key) {
      const target = list.find((p) => p.provider === "anthropic");
      if (target) {
        target.api_key = hints.anthropic_key;
        if (hints.anthropic_base) target.base_url = hints.anthropic_base;
        imported.push("Anthropic");
      }
    }
    if (hints.deepseek_key) {
      let ds = list.find((p) => p.base_url.includes("deepseek.com"));
      if (!ds) {
        ds = {
          id: "deepseek-env",
          name: "DeepSeek",
          provider: "openai",
          base_url: "https://api.deepseek.com/v1",
          api_key: hints.deepseek_key,
          model: "deepseek-chat",
        };
        list.push(ds);
      } else {
        ds.api_key = hints.deepseek_key;
      }
      imported.push("DeepSeek");
    }
    if (imported.length > 0) {
      await syncAndPersist();
      envMsg.value = `已从本机环境变量导入：${imported.join("、")}`;
    } else {
      envErr.value = true;
      envMsg.value = "未在环境变量中找到 OPENAI_API_KEY / ANTHROPIC_API_KEY / DEEPSEEK_API_KEY";
    }
  } catch (e) {
    envErr.value = true;
    envMsg.value = String(e);
  } finally {
    importingEnv.value = false;
  }
}

async function fetchModels() {
  fetchingModels.value = true;
  testMsg.value = "";
  try {
    const p = curProfile.value;
    const list = await api.aiListModels(p.provider, p.base_url, p.api_key);
    remoteModels.value = list;
    if (list.length) {
      p.models = Array.from(new Set([p.model, ...list].filter(Boolean))).slice(0, 40);
      await settings.persist();
    }
    testOk.value = true;
    testMsg.value = list.length ? `已拉取 ${list.length} 个可用模型` : "接口可达，但返回模型列表为空";
  } catch (e) {
    testOk.value = false;
    testMsg.value = String(e);
  } finally {
    fetchingModels.value = false;
  }
}

async function persist() {
  await settings.persist();
}

async function test() {
  await syncAndPersist();
  testing.value = true;
  testOk.value = false;
  testMsg.value = "";
  const t0 = performance.now();
  try {
    const r = await api.aiChat("请只回复两个字：正常", "这是连通性测试。");
    const ms = Math.round(performance.now() - t0);
    testOk.value = r.trim().length > 0;
    testMsg.value = `连通正常（${ms} ms）· 回复：${r.trim().slice(0, 40)}`;
  } catch (e) {
    testOk.value = false;
    testMsg.value = String(e);
  } finally {
    testing.value = false;
  }
}

// ---- AI CLI 探测与自定义管理 ----
const cliList = ref<AiCliStatus[]>([]);
const cliLoading = ref(false);
const newProtocol = ref("cli");
const newCliName = ref("");
const newCliCmd = ref("");
const newCliTpl = ref("");
const editingTplId = ref("");
const editingTplVal = ref("");

function toggleEditTpl(c: AiCliStatus) {
  if (editingTplId.value === c.id) {
    editingTplId.value = "";
    return;
  }
  editingTplId.value = c.id;
  editingTplVal.value = c.task_template || c.command;
}

async function saveCliTpl(c: AiCliStatus) {
  const val = editingTplVal.value.trim();
  if (c.custom) {
    const item = (settings.data.ai_custom_clis ?? []).find((x) => x.id === c.id);
    if (item) item.task_template = val;
  } else {
    const map = { ...(settings.data.ai_cli_templates ?? {}) };
    if (val) map[c.id] = val;
    else delete map[c.id];
    settings.data.ai_cli_templates = map;
  }
  editingTplId.value = "";
  await settings.persist();
  await refreshClis();
  ui.notify(`已更新「${c.name}」的团队调度模板`, "success");
}

async function refreshClis() {
  cliLoading.value = true;
  try {
    cliList.value = await api.aiCliDetect();
  } catch {
    cliList.value = [];
  } finally {
    cliLoading.value = false;
  }
}

function runCliInTerm(c: AiCliStatus) {
  const cmd = c.args ? `${c.command} ${c.args}` : c.command;
  ui.settingsOpen = false;
  window.dispatchEvent(new CustomEvent("emd-terminal-run", { detail: cmd }));
}

function copyInstallCmd(cmd: string) {
  void navigator.clipboard.writeText(cmd).then(() => {
    ui.notify(`已复制：${cmd}`, "success");
  });
}

async function addCustomCli() {
  const command = newCliCmd.value.trim();
  if (!command) return;
  const list = settings.data.ai_custom_clis ?? (settings.data.ai_custom_clis = []);
  list.push({
    id: `cli-${Date.now().toString(36)}`,
    name: newCliName.value.trim() || command.split(/\s+/)[0],
    command,
    acp: newProtocol.value === "acp",
    args: newProtocol.value === "acp" ? newCliTpl.value.trim() : "",
    task_template: newProtocol.value === "acp" ? "" : newCliTpl.value.trim(),
  });
  newCliName.value = "";
  newCliCmd.value = "";
  newCliTpl.value = "";
  await settings.persist();
  await refreshClis();
}

async function removeCustomCli(id: string) {
  settings.data.ai_custom_clis = (settings.data.ai_custom_clis ?? []).filter((c) => c.id !== id);
  await settings.persist();
  await refreshClis();
}

// ---- B7-B 档：本地模型端点 ----
const localTesting = ref(false);
const localOk = ref(false);
const localErr = ref("");
const localElapsed = ref(0);
const localModels = ref<string[]>([]);

async function onLocalToggle() {
  localOk.value = false;
  localErr.value = "";
  await persist();
  if (settings.data.local_llm_enabled) await testLocal();
}

async function testLocal() {
  localTesting.value = true;
  localOk.value = false;
  localErr.value = "";
  try {
    const r = await api.localLlmProbe(settings.data.local_llm_base || null);
    localElapsed.value = r.elapsed_ms;
    localModels.value = r.models;
    if (r.reachable) {
      localOk.value = true;
      const cur = settings.data.local_llm_model.trim();
      if (cur && r.models.length && !r.models.includes(cur)) {
        localErr.value = `当前模型 ${cur} 不在端点可用列表中`;
        localOk.value = false;
      } else if (!cur && r.models.length) {
        await pickLocalModel(r.models[0]);
      }
    } else {
      localErr.value = r.error;
    }
  } catch (e) {
    localErr.value = String(e);
  } finally {
    localTesting.value = false;
  }
}

async function pickLocalModel(m: string) {
  settings.data.local_llm_model = m;
  localOk.value = false;
  localErr.value = "";
  await persist();
}

onMounted(() => {
  ensureProfiles();
  void refreshClis();
});
</script>

<style scoped>
.ai-pane {
  display: flex;
  flex-direction: column;
}
.ai-sec-hd {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding-bottom: 8px;
}
.ai-sec-title {
  font-size: var(--font-ui-size);
  font-weight: 600;
  color: var(--text-normal);
}
.ai-sec-ops {
  display: flex;
  gap: 6px;
}
.ai-sm-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 24px;
  padding: 0 8px;
  border-radius: var(--radius-s);
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  white-space: nowrap;
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.ai-sm-btn:hover:not(:disabled) {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ai-sm-btn:active:not(:disabled) {
  transform: scale(0.96);
}
.ai-sm-btn:disabled {
  opacity: 0.5;
}
.ai-del-btn {
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-faint);
  transition: background var(--anim-hover), color var(--anim-hover);
}
.ai-del-btn:hover {
  background: var(--background-modifier-hover);
  color: var(--text-error);
}
.ai-profiles {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  padding-bottom: 8px;
}
.ai-prof-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 4px 10px;
  border-radius: var(--radius-s);
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  transition: border-color var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.ai-prof-chip:hover {
  border-color: var(--background-modifier-border-hover);
  color: var(--text-normal);
}
.ai-prof-chip:active {
  transform: scale(0.96);
}
.ai-prof-chip.is-on {
  border-color: var(--interactive-accent);
  color: var(--text-normal);
  font-weight: 600;
}
.ai-prof-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--text-faint);
  opacity: 0.45;
  flex-shrink: 0;
}
.ai-prof-dot.is-ok {
  background: var(--text-success);
  opacity: 1;
}
.ai-presets {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 5px;
  padding-bottom: 8px;
  border-bottom: 1px solid var(--background-modifier-border);
}
.ai-presets-lbl {
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
}
.ai-preset-pill {
  padding: 2px 8px;
  border-radius: var(--radius-s);
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  background: var(--background-modifier-hover);
  transition: color var(--anim-hover), background var(--anim-hover), transform var(--anim-press);
}
.ai-preset-pill:hover {
  color: var(--text-normal);
  background: var(--background-modifier-active-hover);
}
.ai-preset-pill:active {
  transform: scale(0.96);
}
.ai-inline-msg {
  margin-top: 6px;
  padding: 5px 8px;
  border-radius: var(--radius-s);
  font-size: var(--font-ui-smaller);
  background: var(--background-primary);
}
.ai-inline-msg.is-ok,
.ai-inline-status.is-ok {
  color: var(--text-success);
}
.ai-inline-msg.is-err,
.ai-inline-status.is-err {
  color: var(--text-error);
}
.ai-inline-status {
  font-size: var(--font-ui-smaller);
  word-break: break-word;
  flex: 1;
}
.ai-pane .st-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 0;
  border-bottom: 1px solid var(--background-modifier-border);
}
.ai-pane .st-row label {
  width: 82px;
  flex-shrink: 0;
  color: var(--text-muted);
}
.ai-pane input {
  flex: 1;
  min-width: 0;
}
.ai-seg {
  display: flex;
  background: var(--interactive-normal);
  border-radius: var(--radius-s);
  padding: 2px;
}
.ai-seg button {
  padding: 4px 14px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
}
.ai-seg button.is-on {
  background: var(--background-primary);
  color: var(--text-normal);
}
.ai-model-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  padding: 6px 0;
  border-bottom: 1px solid var(--background-modifier-border);
}
.ai-ok {
  color: var(--text-success);
  font-size: var(--font-ui-smaller);
}
.st-tip {
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  line-height: 1.6;
  padding: 8px 0 0;
}
.ai-local {
  margin-top: 14px;
  padding-top: 12px;
  border-top: 1px solid var(--background-modifier-border);
}
.ai-local-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.ai-local-title {
  font-size: var(--font-ui-size);
  font-weight: 600;
  color: var(--text-normal);
}
.ai-local-switch {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  cursor: pointer;
}
.ai-local-tip {
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  line-height: 1.6;
  padding: 6px 0 4px;
}
.ai-cli-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
  margin-top: 4px;
}
.ai-cli-card {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 6px 8px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
}
.ai-cli-item {
  display: flex;
  align-items: center;
  gap: 8px;
}
.ai-cli-info {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.ai-cli-name {
  font-size: var(--font-ui-size);
  color: var(--text-normal);
  font-weight: 500;
}
.ai-cli-path,
.ai-cli-tpl {
  font-size: 10px;
  font-family: var(--font-mono);
  color: var(--text-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ai-cli-tpl {
  color: var(--text-muted);
}
.ai-cli-tpl-edit {
  display: flex;
  align-items: center;
  gap: 6px;
  padding-top: 4px;
  border-top: 1px dashed var(--background-modifier-border);
}
.ai-cli-tpl-edit input {
  flex: 1;
  min-width: 0;
  height: 24px;
  font-family: var(--font-mono);
  font-size: 11px;
}
.ai-cli-add {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 8px;
}
.ai-cli-add input {
  flex: 1 1 120px;
  min-width: 0;
  height: 26px;
  font-size: var(--font-ui-smaller);
}
.ai-local-err {
  color: var(--text-error);
  font-size: var(--font-ui-smaller);
  word-break: break-all;
}
.ai-local-list {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
  padding-top: 8px;
}
.ai-local-list-t {
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
}
.ai-local-chip {
  font-size: var(--font-ui-smaller);
  padding: 2px 8px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  background: var(--background-modifier-hover);
  transition: color var(--anim-hover), transform var(--anim-press);
}
.ai-local-chip:active {
  transform: scale(0.96);
}
.ai-local-chip.is-on {
  color: var(--text-accent);
  box-shadow: inset 0 -1px 0 currentColor;
}
.ai-sm-btn.is-accent {
  border-color: var(--interactive-accent);
  color: var(--interactive-accent);
}
.ai-imp-box {
  margin-bottom: 10px;
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  background: var(--background-primary);
  padding: 8px 10px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.ai-imp-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.ai-imp-title {
  font-size: var(--font-ui-smaller);
  font-weight: 600;
  color: var(--text-normal);
}
.ai-imp-ops {
  display: flex;
  gap: 5px;
}
.ai-imp-list {
  max-height: 200px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.ai-imp-row {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 6px 8px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
  cursor: pointer;
  transition: border-color var(--anim-hover);
}
.ai-imp-row.is-picked {
  border-color: var(--interactive-accent);
}
.ai-imp-row input[type="checkbox"] {
  flex: 0 0 auto;
  margin-top: 3px;
}
.ai-imp-info {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.ai-imp-top {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 5px;
}
.ai-imp-name {
  font-size: var(--font-ui-smaller);
  font-weight: 600;
  color: var(--text-normal);
}
.ai-imp-tag {
  padding: 0 5px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-muted);
  font-size: 10px;
  line-height: 15px;
}
.ai-imp-tag.is-cur {
  border-color: var(--text-success);
  color: var(--text-success);
}
.ai-imp-sub {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  font-family: var(--font-mono);
  font-size: 11px;
  color: var(--text-faint);
  word-break: break-all;
}
.ai-imp-empty {
  padding: 8px 4px;
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
}
.ai-imp-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding-top: 4px;
  border-top: 1px solid var(--background-modifier-border);
}
@media (hover: none) {
  .ai-sm-btn:active,
  .ai-prof-chip:active,
  .ai-preset-pill:active,
  .ai-local-chip:active {
    transform: none;
  }
}
</style>
