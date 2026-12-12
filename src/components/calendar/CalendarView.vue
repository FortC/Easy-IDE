<template>
  <div class="calendar-view">
    <header class="cal-header">
      <div class="cal-title">{{ monthTitle }}</div>
      <div class="cal-nav">
        <button v-for="nav in monthNav" :key="nav.delta" class="cal-nav-btn"
          :title="t(nav.label)" @click="shiftMonth(nav.delta)">
          <Icon :name="nav.icon" :size="14" />
        </button>
        <button class="emd-btn" @click="goToday">{{ t("cal.today") }}</button>
      </div>
      <div class="cal-modes" role="group" :aria-label="t('cal.display')">
        <button v-for="mode in modes" :key="mode" :aria-pressed="viewMode === mode"
          @click="viewMode = mode">{{ t('cal.' + mode) }}</button>
      </div>
      <button class="cal-nav-btn" :title="t('c.close')" @click="closeCalendar">
        <Icon name="x" :size="15" />
      </button>
    </header>

    <div class="cal-body">
      <section class="cal-grid-area" :aria-label="monthTitle">
        <div v-if="!loading && !loadError" class="cal-month-summary">{{ tf("cal.monthSummary", { days: activeDays.length, files: monthCount }) }}</div>
        <Transition name="emd-pane" mode="out-in">
        <div v-if="viewMode === 'month'" class="cal-month">
          <div class="cal-weekdays">
            <span v-for="d in weekdays" :key="d">{{ d }}</span>
          </div>
          <div class="cal-grid" @keydown="onGridKey">
            <button v-for="cell in cells" :key="cell.date" class="cal-cell"
              :data-date="cell.date" :tabindex="cell.date === selectedDate ? 0 : -1"
              :aria-label="cell.date + ' · ' + tf('cal.fileCount', { n: cell.total })"
              :aria-current="cell.isToday ? 'date' : undefined" :aria-pressed="cell.date === selectedDate"
              :class="{ 'is-other-month': !cell.current, 'is-today': cell.isToday }"
              @click="selectDate(cell.date)">
              <span class="cal-day-num">{{ cell.day }}</span>
              <span v-if="cell.total" class="cal-cell-detail">
                <span class="cal-first-file">{{ cell.firstName }}</span>
                <span class="cal-activity">
                  <i aria-hidden="true"><b :style="{ transform: 'scaleX(' + Math.min(1, cell.total / peakCount) + ')' }" /></i>
                  {{ cell.total }}
                </span>
              </span>
            </button>
          </div>
        </div>
        <div v-else class="cal-agenda">
          <button v-for="cell in activeDays" :key="cell.date" :aria-pressed="selectedDate === cell.date"
            class="cal-agenda-row" @click="selectDate(cell.date)">
            <strong>{{ cell.day }}</strong>
            <span class="cal-agenda-week">{{ weekdays[cell.weekday] }}</span>
            <span class="cal-agenda-name">{{ cell.firstName }}</span>
            <span>{{ tf("cal.fileCount", { n: cell.total }) }}</span>
          </button>
          <p v-if="!activeDays.length && !loading && !loadError" class="cal-empty">{{ t("cal.noActivity") }}</p>
        </div>
        </Transition>
      </section>

      <aside class="cal-side">
        <div class="cal-side-head">
          <strong>{{ selectedDate }}</strong>
          <span>{{ tf("cal.fileCount", { n: dayFiles.length }) }}</span>
          <button class="cal-nav-btn" :title="t('tp2.refresh')" :disabled="loading" @click="refreshFiles">
            <Icon name="refresh-cw" :size="13" />
          </button>
        </div>
        <button class="cal-daily-btn emd-btn" @click="openDayNote" :disabled="openingDay">
          <Icon name="file-text" :size="13" />{{ t("cal.openDaily") }}
        </button>
        <div v-if="loadError" class="cal-empty" role="alert">{{ t("cal.loadError") }}
          <button class="emd-btn" :title="loadError" @click="refreshFiles">{{ t("cal.retry") }}</button>
        </div>
        <p v-else-if="loading" role="status" class="cal-empty">{{ t("cal.loading") }}</p>
        <div v-else class="cal-file-list">
          <div v-for="group in groupedFiles" :key="group.type" class="cal-group">
            <div class="cal-group-header">{{ group.label }} · {{ group.files.length }}</div>
            <button v-for="f in group.files.slice(0, fileLimit)" :key="f.path" class="cal-file-item"
              :title="f.path" @click="openFile(f)">
              <Icon :name="group.icon" :size="14" /><span class="cal-file-name">{{ f.path.split("/").pop() }}</span>
            </button>
          </div>
          <button v-if="groupedFiles.some(group => group.files.length > fileLimit)" class="emd-btn"
            @click="fileLimit += 50">{{ t("cal.showMore") }}</button>
          <p v-if="!dayFiles.length" class="cal-empty">{{ t("cal.noFiles") }}</p>
        </div>
      </aside>
    </div>

    <!-- 底部：AI 日志生成器（通栏，重点功能） -->
    <div v-if="selectedDate" class="cal-ai-bar" :class="{ 'is-collapsed': !aiBarOpen }">
      <div class="cal-ai-head">
        <Icon name="play" :size="13" class="cal-ai-head-icon" />
        <span class="cal-ai-head-title">{{ t("cal.aiLog") }}</span>
        <span class="cal-ai-head-sub">{{ selectedDate }}</span>
        <button
          ref="tplSelBtn"
          class="cal-ai-tpl-btn"
          :title="t('cal.logTpl')"
          @click="tplSelOpen = !tplSelOpen"
        >
          <Icon name="file-text" :size="11" />
          {{ tf("cal.logTplWith", { name: logTplName || t("cal.logTplDefault") }) }}
          <Icon name="chevron-down" :size="11" />
        </button>
        <button class="cal-ai-fold" :aria-expanded="aiBarOpen" :title="aiBarOpen ? t('cal.fold') : t('cal.unfold')" @click="aiBarOpen = !aiBarOpen">
          <Icon :name="aiBarOpen ? 'chevron-down' : 'chevron-right'" :size="14" />
        </button>
      </div>

      <template v-if="aiBarOpen">
        <div v-if="dayFiles.length > 0" class="cal-ai-body">
          <!-- 左：对话 + 输入 -->
          <div class="cal-ai-left">
            <div class="cal-ai-msgs">
              <div v-if="aiMessages.length === 0" class="cal-ai-placeholder">
                {{ t("cal.aiHint") }}
              </div>
              <div
                v-for="(msg, i) in aiMessages"
                :key="i"
                class="cal-ai-msg"
                :class="msg.role"
              >
                {{ msg.text }}
              </div>
            </div>
            <div v-if="!aiRunning" class="cal-ai-input-row">
              <button class="emd-btn emd-btn-accent cal-ai-gen" @click="generateLog">
                <Icon name="play" :size="12" /> {{ t("cal.generate") }}
              </button>
              <input
                v-model="aiInput"
                type="text"
                class="cal-ai-input"
                :placeholder="t('cal.aiInputPh')"
                @keydown.enter="sendAiMessage"
              />
            </div>
            <div v-else class="cal-ai-loading">
              <Icon name="refresh-cw" :size="13" /> {{ t("ai.thinking") }}
            </div>
          </div>

          <!-- 右：生成结果（可编辑） -->
          <div class="cal-ai-right">
            <textarea
              v-if="generatedLog"
              v-model="generatedLog"
              class="cal-ai-result-input"
            />
            <div v-else class="cal-ai-placeholder cal-ai-result-empty">
              {{ t("cal.resultEmpty") }}
            </div>
            <div v-if="generatedLog" class="cal-ai-actions">
              <button class="emd-btn emd-btn-accent" @click="saveLog">
                <Icon name="check" :size="12" /> {{ t("cal.saveLog") }}
              </button>
            </div>
          </div>
        </div>
        <div v-else class="cal-ai-placeholder cal-ai-nofiles">{{ t("cal.noFiles") }}</div>
      </template>
    </div>

    <!-- 日志模板选择下拉 -->
    <DropdownMenu :open="tplSelOpen" :anchor="tplSelBtn" :items="tplSelItems" @select="onTplSel" @close="tplSelOpen = false" />

    <!-- 日志模板管理弹窗（长文编辑） -->
    <transition name="emd-fade">
      <div v-if="tplModalOpen" class="emd-modal-bg" @click.self="tplModalOpen = false">
        <div class="emd-modal cal-tpl-modal">
          <div class="cal-tpl-head">
            <span class="cal-tpl-title">{{ t("cal.logTpl") }}</span>
            <span class="cal-tpl-dir">{{ tf("cal.tplDirHint", { dir: logTplDir }) }}</span>
            <button class="emd-btn" @click="tplModalOpen = false">
              <Icon name="x" :size="12" /> {{ t("c.close") }}
            </button>
          </div>
          <div class="cal-tpl-body">
            <!-- 左：模板列表 -->
            <div class="cal-tpl-side">
              <div class="cal-tpl-side-btns">
                <button class="emd-btn emd-btn-accent" :title="t('cal.tplNew')" @click="createLogTpl">
                  <Icon name="plus" :size="13" />
                </button>
                <button class="emd-btn" :title="t('tp2.refresh')" @click="refreshLogTemplates">
                  <Icon name="refresh-cw" :size="13" />
                </button>
              </div>
              <div
                class="emd-tree-item cal-tpl-item"
                :class="{ 'is-active': tplEditing === null }"
                @click="loadTpl(null)"
              >
                <Icon name="file-text" :size="13" />
                <span class="cal-tpl-name">{{ t("cal.logTplDefault") }}</span>
              </div>
              <div
                v-for="tp in logTemplates"
                :key="tp.path"
                class="emd-tree-item cal-tpl-item"
                :class="{ 'is-active': tplEditing?.path === tp.path }"
                @click="loadTpl(tp)"
              >
                <Icon name="file-text" :size="13" />
                <span class="cal-tpl-name" :title="tp.path">{{ tp.name }}</span>
              </div>
              <div v-if="logTemplates.length === 0" class="cal-tpl-side-empty">
                {{ t("cal.tplListEmpty") }}
              </div>
            </div>
            <!-- 右：长文编辑器 -->
            <div class="cal-tpl-editor">
              <div class="cal-tpl-edit-head">
                <span class="cal-tpl-edit-name">{{ tplEditing ? tplEditing.name : t("cal.logTplDefault") }}</span>
                <template v-if="tplEditing">
                  <button class="emd-btn" @click="renameLogTpl">
                    <Icon name="pencil" :size="12" /> {{ t("cal.tplRename") }}
                  </button>
                  <button class="emd-btn cal-tpl-danger" @click="deleteLogTpl">
                    <Icon name="trash-2" :size="12" /> {{ t("c.delete") }}
                  </button>
                </template>
                <button v-else class="emd-btn" @click="tplContent = DEFAULT_LOG_TEMPLATE">
                  {{ t("cal.tplReset") }}
                </button>
              </div>
              <textarea
                v-model="tplContent"
                class="cal-tpl-textarea"
                :placeholder="t('cal.tplLongPh')"
              />
              <div class="cal-tpl-edit-actions">
                <span class="cal-tpl-vars">{{ t("cal.tplVars") }}</span>
                <button class="emd-btn emd-btn-accent" @click="saveTplEdit">{{ t("c.save") }}</button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </transition>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from "vue";
import Icon from "../common/Icon.vue";
import DropdownMenu, { type DropItem } from "../common/DropdownMenu.vue";
import { api } from "../../ipc/tauri";
import { useUiStore } from "../../stores/ui";
import { useEditorStore } from "../../stores/editor";
import { useSettingsStore } from "../../stores/settings";
import { useVaultStore } from "../../stores/vault";
import {
  listLogTemplates,
  logTemplatesDir,
  DEFAULT_LOG_TEMPLATE,
  LOG_TEMPLATE_STARTER,
  type LogTemplateFile,
} from "../../lib/logTemplate";
import { locale, t, tf } from "../../i18n";

const ui = useUiStore();
const editor = useEditorStore();
const settings = useSettingsStore();
const vault = useVaultStore();

const now = new Date();
const viewYear = ref(now.getFullYear());
const viewMonth = ref(now.getMonth() + 1);
const selectedDate = ref(mtimeToDateStr(now.getTime() / 1000));
const modes = ["month", "agenda"] as const;
const viewMode = ref<typeof modes[number]>("month");
const monthNav = [
  { delta: -12, label: "cal.prevYear", icon: "chevrons-left" },
  { delta: -1, label: "cal.prevMonth", icon: "chevron-left" },
  { delta: 1, label: "cal.nextMonth", icon: "chevron-right" },
  { delta: 12, label: "cal.nextYear", icon: "chevrons-right" },
];
const monthTitle = computed(() => new Intl.DateTimeFormat(locale.value, { year: "numeric", month: "long" })
  .format(new Date(viewYear.value, viewMonth.value - 1, 1)));
const fileLimit = ref(50);
const openingDay = ref(false);
const loading = ref(false);
const loadError = ref("");
let scanId = 0;
let logId = 0;
const allFiles = shallowRef<{ path: string; mtime: number; kind: string }[]>([]);

// AI 日志
const aiInput = ref("");
const aiRunning = ref(false);
const aiMessages = ref<{ role: "user" | "assistant"; text: string }[]>([]);
const generatedLog = ref("");
const aiBarOpen = ref(false);
const drafts = new Map<string, { input: string; log: string; messages: typeof aiMessages.value }>();

// 日志模板（文件化规则，参考笔记模板）
const logTemplates = ref<LogTemplateFile[]>([]);
/** 选中的模板名，空 = 内置默认 */
const logTplName = ref("");
const tplSelOpen = ref(false);
const tplSelBtn = ref<HTMLElement>();
const tplModalOpen = ref(false);
const tplEditing = ref<LogTemplateFile | null>(null);
const tplContent = ref("");
const logTplDir = computed(() => logTemplatesDir());

const tplSelItems = computed<DropItem[]>(() => [
  { key: "d:", label: t("cal.logTplDefault"), icon: "file-text" },
  ...logTemplates.value.map((tp) => ({ key: `f:${tp.name}`, label: tp.name, icon: "file-text" })),
  { key: "sep", label: "", separator: true },
  { key: "manage", label: t("cal.tplManage"), icon: "pencil" },
]);

async function refreshLogTemplates() {
  const root = vault.root;
  const templates = await listLogTemplates();
  if (root === vault.root) logTemplates.value = templates;
}

async function onTplSel(key: string) {
  tplSelOpen.value = false;
  if (key === "manage") {
    tplModalOpen.value = true;
    await refreshLogTemplates();
    loadTpl(logTplName.value ? logTemplates.value.find((x) => x.name === logTplName.value) ?? null : null);
    return;
  }
  const name = key.startsWith("f:") ? key.slice(2) : "";
  logTplName.value = name;
  settings.data.log_template_name = name;
  await settings.persist();
}

/** 当前生效的生成规则（文件模板全文，或内置默认） */
async function currentRules(): Promise<string> {
  if (logTplName.value) {
    const f = logTemplates.value.find((x) => x.name === logTplName.value);
    if (f) {
      try {
        return await api.readTextFile(f.path);
      } catch {
        /* 文件丢失则回落默认 */
      }
    }
  }
  return settings.data.log_template || DEFAULT_LOG_TEMPLATE;
}

async function loadTpl(tp: LogTemplateFile | null) {
  tplEditing.value = tp;
  if (tp) {
    try {
      tplContent.value = await api.readTextFile(tp.path);
    } catch {
      tplContent.value = "";
    }
  } else {
    tplContent.value = settings.data.log_template || DEFAULT_LOG_TEMPLATE;
  }
}

async function saveTplEdit() {
  if (tplEditing.value) {
    try {
      await api.writeTextFile(tplEditing.value.path, tplContent.value);
    } catch (e) {
      ui.notify(String(e), "error");
    }
  } else {
    settings.data.log_template = tplContent.value;
    await settings.persist();
  }
}

async function createLogTpl() {
  const name = await ui.prompt("新建日志模板", { placeholder: t("cal.tplNamePh") });
  if (!name || !name.trim()) return;
  const dir = logTemplatesDir();
  let rel = `${dir}/${name.trim()}.md`;
  try {
    if (await api.pathExists(rel)) {
      ui.notify(t("cal.tplExists"), "error");
      return;
    }
    await api.writeTextFile(rel, LOG_TEMPLATE_STARTER);
    await vault.refreshParents(rel);
    await refreshLogTemplates();
    await loadTpl(logTemplates.value.find((x) => x.path === rel) ?? null);
  } catch (e) {
    ui.notify(String(e), "error");
  }
}

async function renameLogTpl() {
  if (!tplEditing.value) return;
  const name = await ui.prompt(t("cal.tplRename"), {
    initial: tplEditing.value.name,
    placeholder: t("cal.tplNamePh"),
  });
  if (!name || !name.trim() || name.trim() === tplEditing.value.name) return;
  try {
    const newPath = await api.renamePath(tplEditing.value.path, name.trim());
    await vault.refreshParents(newPath);
    await refreshLogTemplates();
    await loadTpl(logTemplates.value.find((x) => x.path === newPath) ?? null);
    if (logTplName.value) logTplName.value = logTemplates.value.find((x) => x.path === newPath)?.name ?? logTplName.value;
  } catch (e) {
    ui.notify(String(e), "error");
  }
}

async function deleteLogTpl() {
  if (!tplEditing.value) return;
  if (!(await ui.confirm(tf("cal.tplDelConfirm", { name: tplEditing.value.name }), { title: t("c.delete"), danger: true }))) return;
  try {
    const path = tplEditing.value.path;
    const name = tplEditing.value.name;
    await api.deletePath(path);
    await vault.refreshParents(path);
    await refreshLogTemplates();
    if (logTplName.value === name) {
      logTplName.value = "";
      settings.data.log_template_name = "";
      await settings.persist();
    }
    await loadTpl(null);
  } catch (e) {
    ui.notify(String(e), "error");
  }
}

const weekdays = computed(() => [1, 2, 3, 4, 5, 6, 7].map((d) => t(`cal.wd${d}`)));

function mtimeToDateStr(unixSec: number): string {
  const d = new Date(unixSec * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

// ---- 类型判断 ----
function isJot(path: string): boolean {
  return (
    path.startsWith("jots/") ||
    path.startsWith("daily/") ||
    path.startsWith((settings.data.jot_dir || "jots") + "/") ||
    path.includes("小计-")
  );
}

// IPC 返回的快照按本地日期建立索引。翻月和选日均不再扫描全库。
const byDate = computed(() => {
  const days = new Map<string, typeof allFiles.value>();
  for (const file of allFiles.value) {
    const date = mtimeToDateStr(file.mtime);
    const bucket = days.get(date);
    if (bucket) bucket.push(file);
    else days.set(date, [file]);
  }
  return days;
});

const cells = computed(() => {
  const year = viewYear.value;
  const month = viewMonth.value - 1;
  const offset = (new Date(year, month, 1).getDay() + 6) % 7;
  const today = mtimeToDateStr(Date.now() / 1000);
  return Array.from({ length: 42 }, (_, i) => {
    const day = new Date(year, month, 1 - offset + i);
    const date = mtimeToDateStr(day.getTime() / 1000);
    const files = byDate.value.get(date);
    return { date, day: day.getDate(), weekday: i % 7, current: day.getMonth() === month,
      isToday: date === today, total: files?.length ?? 0, firstName: files?.[0]?.path.split("/").pop() };
  });
});
const activeDays = computed(() => cells.value.filter(cell => cell.current && cell.total).reverse());
const peakCount = computed(() => Math.max(1, ...activeDays.value.map(day => day.total)));
const monthCount = computed(() => activeDays.value.reduce((total, day) => total + day.total, 0));
const dayFiles = computed(() => byDate.value.get(selectedDate.value) ?? []);

// ---- 分组展示 ----
const groupedFiles = computed(() => {
  const files = dayFiles.value;
  return [
    {
      type: "notes",
      label: t("cal.noteN"),
      icon: "file-text",
      files: files.filter((f) => f.kind === "md" && !isJot(f.path)),
    },
    {
      type: "jots",
      label: t("cal.jotN"),
      icon: "pencil",
      files: files.filter((f) => f.kind === "md" && isJot(f.path)),
    },
    {
      type: "canvases",
      label: t("cal.canvasN"),
      icon: "layout-grid",
      files: files.filter((f) => f.kind === "canvas"),
    },
    {
      type: "graphs",
      label: t("cal.graphN"),
      icon: "share-2",
      files: files.filter((f) => f.kind === "graph"),
    },
    {
      type: "images",
      label: t("cal.imageN"),
      icon: "image",
      files: files.filter((f) => f.kind === "image"),
    },
  ].filter((g) => g.files.length > 0);
});

// ---- AI 日志生成 ----
async function generateLog() {
  if (aiRunning.value || dayFiles.value.length === 0) return;
  const request = ++logId;
  const date = selectedDate.value;
  aiRunning.value = true;
  aiMessages.value = [];
  generatedLog.value = "";
  aiMessages.value.push({ role: "user", text: t("cal.generate") });
  try {
    const mdFiles = dayFiles.value.filter((f) => f.kind === "md");
    const contents: string[] = [];
    for (const f of mdFiles.slice(0, 15)) {
      try {
        if (request !== logId) return;
        const text = await api.readTextFile(f.path);
        contents.push(`### ${f.path}\n${text.slice(0, 800)}`);
      } catch { /* 跳过 */ }
    }
    const ctx = contents.join("\n\n") || "(无笔记内容)";

    // 规则 = 选中的文件模板全文（可为很长的公司规范/技能文档）或内置默认
    const rules = await currentRules();
    if (request !== logId) return;
    let prompt = rules.replace(/\{\{date\}\}/gi, date);
    if (/\{\{items\}\}/i.test(prompt)) {
      prompt = prompt.replace(/\{\{items\}\}/gi, ctx);
    } else {
      prompt += `\n\n当天编辑的素材：\n${ctx}`;
    }

    const sys = `你是日志生成助手。《生成规则》来自用户配置，可能是一份很长的公司规范或技能文档，必须逐条严格遵守，与用户素材冲突时以规则为准。规则中若已包含输出格式，按格式输出；输出纯 Markdown 正文，不要任何解释或代码块围栏。用户可以通过后续对话继续调整结果。`;

    const result = await api.aiChat(`《生成规则》\n${prompt}`, sys);
    if (request !== logId) return;
    generatedLog.value = result;
    aiMessages.value.push({ role: "assistant", text: t("cal.generated") });
  } catch (e) {
    if (request !== logId) return;
    aiMessages.value.push({ role: "assistant", text: `${t("ai.noKey")}: ${e}` });
  } finally {
    if (request === logId) aiRunning.value = false;
  }
}

async function sendAiMessage() {
  const msg = aiInput.value.trim();
  if (!msg || aiRunning.value) return;
  const request = ++logId;
  aiInput.value = "";
  aiRunning.value = true;
  aiMessages.value.push({ role: "user", text: msg });
  try {
    const rules = await currentRules();
    if (request !== logId) return;
    const sys = `你是日志调整助手，必须继续遵守《生成规则》。
《生成规则》：
${rules}
${generatedLog.value ? `\n当前生成的日志：\n${generatedLog.value}\n` : ""}
根据用户的要求修改日志内容，直接输出修改后的完整日志，不要解释。`;
    const result = await api.aiChat(msg, sys);
    if (request !== logId) return;
    generatedLog.value = result;
    aiMessages.value.push({ role: "assistant", text: t("cal.updated") });
  } catch (e) {
    if (request !== logId) return;
    aiMessages.value.push({ role: "assistant", text: String(e) });
  } finally {
    if (request === logId) aiRunning.value = false;
  }
}

async function saveLog() {
  if (!generatedLog.value || !selectedDate.value) return;
  const name = tf("cal.logFileName", { d: selectedDate.value });
  const path = `${name}.md`;
  const content = generatedLog.value;
  const request = logId;
  try {
    const exists = await api.pathExists(path);
    if (request !== logId) return;
    if (exists) {
      await editor.openNote(path);
      if (request !== logId || editor.activePath !== path) return;
      editor.setContent(content);
      await editor.save(path);
    } else {
      await vault.newNote(null, name, content);
    }
    if (request === logId) void refreshFiles();
  } catch (e) {
    ui.notify(String(e), "error");
  }
}

// ---- 导航 ----
function shiftMonth(delta: number) {
  const target = new Date(viewYear.value, viewMonth.value - 1 + delta, 1);
  const lastDay = new Date(target.getFullYear(), target.getMonth() + 1, 0).getDate();
  target.setDate(Math.min(Number(selectedDate.value.slice(-2)), lastDay));
  selectDate(mtimeToDateStr(target.getTime() / 1000));
}
function goToday() {
  selectDate(mtimeToDateStr(Date.now() / 1000));
}
function clearLog() {
  logId++;
  aiRunning.value = false;
  generatedLog.value = "";
  aiInput.value = "";
  aiMessages.value = [];
}
function selectDate(date: string) {
  if (date === selectedDate.value) return;
  if (generatedLog.value || aiInput.value || aiMessages.value.length) {
    drafts.set(selectedDate.value, { input: aiInput.value, log: generatedLog.value, messages: aiMessages.value });
  } else {
    drafts.delete(selectedDate.value);
  }
  const [year, month] = date.split("-").map(Number);
  viewYear.value = year;
  viewMonth.value = month;
  selectedDate.value = date;
  fileLimit.value = 50;
  clearLog();
  const draft = drafts.get(date);
  if (draft) {
    aiInput.value = draft.input;
    generatedLog.value = draft.log;
    aiMessages.value = draft.messages;
  }
}
async function openDayNote() {
  if (openingDay.value) return;
  openingDay.value = true;
  const request = logId;
  const [year, month, day] = selectedDate.value.split("-").map(Number);
  const date = new Date();
  date.setFullYear(year, month - 1, day);
  try {
    const { openDailyNote } = await import("../../lib/actions");
    if (request !== logId) return;
    await openDailyNote(date);
    if (request === logId) ui.view = "editor";
  } catch (e) {
    ui.notify(String(e), "error");
  } finally {
    openingDay.value = false;
  }
}
async function onGridKey(event: KeyboardEvent) {
  const offsets: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 };
  const offset = offsets[event.key];
  if (!offset) return;
  event.preventDefault();
  const grid = event.currentTarget as HTMLElement;
  const [y, m, d] = selectedDate.value.split("-").map(Number);
  selectDate(mtimeToDateStr(new Date(y, m - 1, d + offset).getTime() / 1000));
  await nextTick();
  grid.querySelector<HTMLButtonElement>('[aria-pressed="true"]')?.focus();
}
async function refreshFiles() {
  const request = ++scanId;
  loading.value = true;
  loadError.value = "";
  try {
    const files = await api.listAllFilesWithMtime();
    if (request === scanId) allFiles.value = files;
  } catch (e) {
    if (request === scanId) loadError.value = String(e);
  } finally {
    if (request === scanId) loading.value = false;
  }
}
async function openFile(f: { path: string; kind: string }) {
  if (f.kind === "canvas") {
    ui.canvasPath = f.path;
    ui.view = "canvas";
  } else if (f.kind === "graph") {
    ui.graphPath = f.path;
    ui.view = "graph";
  } else if (f.kind === "image") {
    ui.imagePreview = f.path;
  } else {
    const request = logId;
    try {
      await editor.openNote(f.path);
      if (request === logId) ui.view = "editor";
    } catch (e) {
      ui.notify(String(e), "error");
    }
  }
}
function closeCalendar() {
  ui.view = "editor";
}

watch(() => vault.root, () => {
  allFiles.value = [];
  drafts.clear();
  fileLimit.value = 50;
  clearLog();
  tplSelOpen.value = false;
  tplModalOpen.value = false;
  tplEditing.value = null;
  logTemplates.value = [];
  logTplName.value = settings.data.log_template_name || "";
  void refreshLogTemplates();
  void refreshFiles();
}, { immediate: true, flush: "sync" });
onBeforeUnmount(() => { scanId++; logId++; });

</script>

<style scoped>
.calendar-view {
  container-type: inline-size;
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
  color: var(--text-normal);
  background: var(--background-primary);
  overflow: hidden;
}
.cal-header, .cal-nav, .cal-modes, .cal-side-head, .cal-file-item, .cal-activity {
  display: flex;
  align-items: center;
}
.cal-header {
  flex-wrap: wrap;
  gap: 6px 12px;
  padding: 12px 16px;
  border-bottom: 1px solid var(--background-modifier-border);
}
.cal-title { font-size: 18px; font-weight: 650; font-variant-numeric: tabular-nums; }
.cal-nav { gap: 2px; }
.cal-nav-btn {
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
}
.cal-modes {
  gap: 2px;
  margin-left: auto;
  padding: 2px;
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
}
.cal-modes button {
  padding: 3px 8px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
}
.cal-modes button[aria-pressed="true"] {
  color: var(--text-normal);
  background: var(--background-primary);
  box-shadow: var(--shadow-l1);
}
.cal-body {
  display: grid;
  grid-template-columns: minmax(0, 1fr) clamp(170px, 30%, 280px);
  flex: 1;
  min-height: 0;
  overflow: auto;
}
.cal-grid-area { display: flex; flex-direction: column; padding: 14px 16px; min-width: 0; overflow: auto; }
.cal-month { display: flex; flex: 1; flex-direction: column; }
.cal-grid { flex: 1; grid-auto-rows: minmax(42px, 1fr); }
.cal-month-summary, .cal-side-head span, .cal-group-header, .cal-empty, .cal-agenda-week {
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
}
.cal-month-summary { margin-bottom: 12px; }
.cal-weekdays, .cal-grid { display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); }
.cal-weekdays { text-align: center; color: var(--text-muted); font-size: var(--font-ui-smaller); }
.cal-weekdays span { padding-bottom: 6px; }
.cal-grid {
  border-top: 1px solid var(--background-modifier-border);
  border-left: 1px solid var(--background-modifier-border);
}
.cal-cell {
  position: relative;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  align-items: flex-start;
  gap: 4px;
  min-height: clamp(42px, 7vh, 70px);
  padding: 7px;
  border-right: 1px solid var(--background-modifier-border);
  border-bottom: 1px solid var(--background-modifier-border);
  color: var(--text-normal);
  font-variant-numeric: tabular-nums;
}
.cal-cell.is-other-month { color: var(--text-faint); }
.cal-cell.is-today .cal-day-num { text-decoration: underline; text-underline-offset: 3px; font-weight: 700; }
.cal-day-num { line-height: 1.2; font-size: 15px; }
.cal-activity { gap: 4px; max-width: 100%; font-size: var(--font-ui-smaller); overflow: hidden; color: var(--text-muted); }
.cal-cell-detail { display: grid; gap: 3px; min-width: 0; max-width: 100%; }
.cal-first-file { display: none; }
.cal-activity i {
  display: block;
  width: 16px;
  height: 3px;
  flex: none;
  border-radius: var(--radius-s);
  background: var(--background-modifier-border);
  overflow: hidden;
}
.cal-activity b { display: block; height: 100%; background: var(--interactive-accent); transform-origin: left; }
@container (min-width: 760px) {
  .cal-first-file {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-muted);
    font-size: var(--font-ui-smaller);
  }
}

.cal-agenda-row {
  display: grid;
  grid-template-columns: 2ch auto minmax(0, 1fr) auto;
  gap: 8px;
  align-items: baseline;
  width: 100%;
  text-align: left;
  padding: 9px 6px;
  border-bottom: 1px solid var(--background-modifier-border);
}
.cal-agenda-row strong { font-size: 18px; font-variant-numeric: tabular-nums; }
.cal-agenda-row > span:last-child { color: var(--text-muted); font-size: var(--font-ui-smaller); }
.cal-agenda-name, .cal-file-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.cal-file-item:hover, .cal-agenda-row:hover, .cal-cell:hover, .cal-nav-btn:hover {
  background: var(--background-modifier-hover);
}
.cal-cell[aria-pressed="true"], .cal-agenda-row[aria-pressed="true"] {
  background: var(--interactive-accent-hover-alt);
  box-shadow: inset 2px 0 var(--interactive-accent);
}
.cal-side {
  min-height: 0;
  display: flex;
  flex-direction: column;
  border-left: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
}
.cal-side-head { flex-wrap: wrap; gap: 6px; justify-content: space-between; padding: 12px; }
.cal-side-head span { margin-left: auto; }
.cal-daily-btn { align-self: flex-start; margin: 0 12px 8px; }
.cal-file-list { padding: 0 8px 8px; overflow: auto; }
.cal-group-header { padding: 6px 4px; }
.cal-file-item { width: 100%; gap: 8px; padding: 5px; text-align: left; border-radius: var(--radius-s); }
.cal-file-item svg { color: var(--text-muted); flex: none; }
.cal-empty { padding: 8px 12px; }
.calendar-view button { transition: transform var(--anim-press); }
.calendar-view button:focus-visible { outline-offset: -2px; z-index: 1; }
@media (hover: hover) {
  .calendar-view button:active { transform: scale(0.96); }
}
@container (max-width: 570px) {
  .cal-header { gap: 6px; padding: 8px; }
  .cal-grid-area { padding: 8px; overflow: visible; }
  .cal-body { grid-template-columns: minmax(0, 1fr); grid-template-rows: auto minmax(100px, 1fr); }
  .cal-side { border-left: 0; border-top: 1px solid var(--background-modifier-border); }
  .cal-month-summary { margin-bottom: 6px; }
  .cal-grid { grid-auto-rows: minmax(34px, auto); }
  .cal-activity i { width: 7px; }
  .cal-ai-head-sub { display: none; }
  .cal-ai-input { min-width: 0; }
  .cal-ai-body { flex-direction: column; overflow: auto; }
  .cal-ai-body .cal-ai-right, .cal-ai-body .cal-ai-left { min-height: 96px; }
  .cal-cell { min-height: 34px; padding: 4px; gap: 2px; }
  .cal-ai-head { flex-wrap: wrap; }
}
/* AI 日志生成器：底部通栏重点区 */
.cal-ai-bar {
  flex-shrink: 0;
  height: min(40%, 320px);
  display: flex;
  flex-direction: column;
  border-top: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
  overflow: hidden;
}
.cal-ai-bar.is-collapsed {
  height: auto;
}
.cal-ai-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 16px;
  flex-shrink: 0;
}
.cal-ai-head-icon {
  color: var(--text-accent);
}
.cal-ai-head-title {
  color: var(--text-normal);
  font-weight: 600;
  font-size: 14px;
}
.cal-ai-head-sub {
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
}
.cal-ai-tpl-btn {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 24px;
  padding: 0 8px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
}
.cal-ai-tpl-btn:hover { color: var(--text-normal); background: var(--background-modifier-hover); }
.cal-ai-fold {
  width: 26px;
  height: 26px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
}
.cal-ai-fold:hover { background: var(--background-modifier-hover); color: var(--text-normal); }

/* 日志模板管理弹窗 */
.cal-tpl-modal {
  width: min(860px, 92vw);
  height: min(600px, 86vh);
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.cal-tpl-head {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-shrink: 0;
}
.cal-tpl-title {
  font-weight: 600;
  color: var(--text-normal);
  font-size: var(--font-ui-medium);
}
.cal-tpl-dir {
  flex: 1;
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.cal-tpl-body {
  flex: 1;
  min-height: 0;
  display: flex;
  gap: 12px;
}
.cal-tpl-side {
  width: 210px;
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
  overflow-y: auto;
  border-right: 1px solid var(--background-modifier-border);
  padding-right: 8px;
}
.cal-tpl-side-btns {
  display: flex;
  gap: 4px;
  margin-bottom: 4px;
}
.cal-tpl-item {
  gap: 7px;
  flex-shrink: 0;
}
.cal-tpl-name {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.cal-tpl-side-empty {
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  padding: 12px 6px;
  line-height: 1.6;
}
.cal-tpl-editor {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.cal-tpl-edit-head {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}
.cal-tpl-edit-name {
  flex: 1;
  font-weight: 600;
  color: var(--text-normal);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.cal-tpl-danger:hover {
  color: var(--text-error);
}
.cal-tpl-textarea {
  flex: 1;
  min-height: 0;
  resize: none;
  font-family: var(--font-text);
  font-size: 13px;
  line-height: 1.7;
  padding: 10px 12px;
}
.cal-tpl-edit-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  justify-content: flex-end;
  flex-shrink: 0;
}
.cal-tpl-vars {
  flex: 1;
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
}
.cal-ai-body {
  flex: 1;
  min-height: 0;
  display: flex;
  gap: 14px;
  padding: 4px 16px 12px;
}
.cal-ai-left,
.cal-ai-right {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.cal-ai-right {
  flex: 1.25;
}
.cal-ai-msgs {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 4px 0;
}
.cal-ai-msg {
  font-size: var(--font-ui-size);
  padding: 5px 10px;
  border-radius: var(--radius-m);
  line-height: 1.5;
  max-width: 86%;
  white-space: pre-wrap;
}
.cal-ai-msg.user {
  background: var(--interactive-accent-hover-alt);
  color: var(--text-accent);
  align-self: flex-end;
}
.cal-ai-msg.assistant {
  background: var(--background-modifier-hover);
  color: var(--text-muted);
  align-self: flex-start;
}
.cal-ai-placeholder {
  color: var(--text-faint);
  font-size: var(--font-ui-smaller);
  line-height: 1.7;
}
.cal-ai-result-empty {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
}
.cal-ai-result-input {
  flex: 1;
  width: 100%;
  min-height: 0;
  font-family: var(--font-text);
  font-size: 13px;
  line-height: 1.6;
  resize: none;
}
.cal-ai-actions {
  display: flex;
  justify-content: flex-end;
  gap: 6px;
}
.cal-ai-input-row {
  display: flex;
  gap: 8px;
  align-items: center;
  flex-shrink: 0;
}
.cal-ai-gen { flex-shrink: 0; }
.cal-ai-input { flex: 1; height: 32px; font-size: 13px; }
.cal-ai-loading {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--text-accent);
  font-size: var(--font-ui-size);
  padding: 6px 0;
}
.cal-ai-nofiles {
  padding: 16px;
  text-align: center;
}
</style>
