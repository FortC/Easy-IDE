<template>
  <Teleport to="body">
    <div v-if="rep" class="or-backdrop" @mousedown.self="close">
      <div class="or-modal" role="dialog" aria-modal="true" :aria-label="rep.title">
        <div class="or-head">
          <Icon
            :name="rep.kind === 'error' ? 'x' : rep.kind === 'warning' ? 'alert-triangle' : 'check'"
            :size="15"
            :class="'or-ic-' + rep.kind"
          />
          <span class="or-title">{{ rep.title }}</span>
          <span v-if="rep.revision" class="or-rev">{{ rep.revision }}</span>
          <span v-if="rep.durationMs != null" class="or-dur">{{ formatDur(rep.durationMs) }}</span>
          <button class="or-x" aria-label="关闭" @click="close">
            <Icon name="x" :size="14" />
          </button>
        </div>

        <div class="or-body">
          <div class="or-summary" :class="'is-' + rep.kind">{{ rep.summary }}</div>

          <div v-if="rep.command" class="or-cmd" :title="rep.command">
            <Icon name="terminal" :size="12" />
            <span>{{ rep.command }}</span>
          </div>

          <div v-if="rep.files && rep.files.length > 0" class="or-sec">
            <div class="or-sec-hd">
              <span>涉及文件（{{ rep.files.length }}）</span>
              <span class="or-sec-tip">点击文件可在编辑器中打开</span>
            </div>
            <div class="or-files">
              <button
                v-for="f in rep.files"
                :key="f.status + ':' + f.path"
                class="or-file-row"
                :disabled="f.status === 'D'"
                :title="f.path"
                @click="openFile(f.path)"
              >
                <span class="or-st" :class="'st-' + stClass(f.status)">{{ f.status }}</span>
                <span class="or-path">{{ f.path }}</span>
              </button>
            </div>
          </div>

          <div v-if="rep.output" class="or-sec">
            <div class="or-sec-hd">
              <span>命令输出日志</span>
            </div>
            <pre class="or-log">{{ rep.output }}</pre>
          </div>
        </div>

        <div class="or-foot">
          <button v-if="rep.output || rep.summary" class="emd-btn" @click="copyLog">
            <Icon name="copy" :size="12" /> 复制详情
          </button>
          <button class="emd-btn emd-btn-accent" @click="close">关闭</button>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted } from "vue";
import Icon from "./Icon.vue";
import { useUiStore } from "../../stores/ui";
import { useEditorStore } from "../../stores/editor";

const ui = useUiStore();
const editor = useEditorStore();
const rep = computed(() => ui.reportModal);

function formatDur(ms: number): string {
  return ms >= 1000 ? `${(ms / 1000).toFixed(1)}s` : `${ms}ms`;
}

function stClass(s: string): string {
  if (s === "A") return "a";
  if (s === "D") return "d";
  if (s === "C") return "c";
  return "m";
}

function close() {
  ui.reportModal = null;
}

async function openFile(path: string) {
  close();
  try {
    await editor.openNote(path);
    ui.view = "editor";
  } catch (e) {
    ui.notify(`无法打开文件：${String(e)}`, "error");
  }
}

function copyLog() {
  const r = rep.value;
  if (!r) return;
  const text = [r.title, r.summary, r.command ? `$ ${r.command}` : "", r.output || ""]
    .filter(Boolean)
    .join("\n\n");
  void navigator.clipboard.writeText(text);
  ui.notify("已复制执行详情", "success");
}

function onKey(e: KeyboardEvent) {
  if (e.key === "Escape" && rep.value) {
    e.preventDefault();
    close();
  }
}

onMounted(() => document.addEventListener("keydown", onKey, true));
onBeforeUnmount(() => document.removeEventListener("keydown", onKey, true));
</script>

<style scoped>
.or-backdrop {
  position: fixed;
  inset: 0;
  z-index: 1200;
  background: var(--background-modifier-cover);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 20px;
}
.or-modal {
  width: min(580px, 92vw);
  max-height: 82vh;
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-l);
  box-shadow: var(--shadow-l2);
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.or-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px 16px;
  border-bottom: 1px solid var(--background-modifier-border);
}
.or-ic-success {
  color: var(--text-success);
}
.or-ic-warning {
  color: var(--text-warning);
}
.or-ic-error {
  color: var(--text-error);
}
.or-ic-info {
  color: var(--interactive-accent);
}
.or-title {
  font-size: var(--font-ui-medium);
  font-weight: 600;
  color: var(--text-normal);
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.or-rev {
  font-family: var(--font-monospace);
  font-size: 11px;
  padding: 1px 6px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  color: var(--text-accent);
}
.or-dur {
  font-size: 11px;
  color: var(--text-faint);
}
.or-x {
  width: 24px;
  height: 24px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.or-x:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.or-x:active {
  transform: scale(0.94);
}
.or-body {
  padding: 14px 16px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.or-summary {
  padding: 8px 11px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border-left: 3px solid var(--interactive-accent);
  font-size: var(--font-ui-size);
  color: var(--text-normal);
  line-height: 1.5;
}
.or-summary.is-success {
  border-left-color: var(--text-success);
}
.or-summary.is-warning {
  border-left-color: var(--text-warning);
}
.or-summary.is-error {
  border-left-color: var(--text-error);
}
.or-cmd {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 5px 9px;
  border-radius: var(--radius-s);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
  font-family: var(--font-monospace);
  font-size: 11px;
  color: var(--text-muted);
  overflow: hidden;
}
.or-cmd span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.or-sec {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.or-sec-hd {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  font-weight: 600;
}
.or-sec-tip {
  font-weight: 400;
  color: var(--text-faint);
}
.or-files {
  max-height: 210px;
  overflow-y: auto;
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-s);
  background: var(--background-primary);
  padding: 4px;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.or-file-row {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 4px 8px;
  border-radius: var(--radius-s);
  text-align: left;
  font-size: 12px;
  color: var(--text-normal);
  transition: background var(--anim-hover), transform var(--anim-press);
}
.or-file-row:hover:not(:disabled) {
  background: var(--background-modifier-hover);
}
.or-file-row:active:not(:disabled) {
  transform: scale(0.99);
}
.or-file-row:disabled {
  opacity: 0.65;
  cursor: default;
}
.or-st {
  width: 16px;
  text-align: center;
  font-family: var(--font-monospace);
  font-size: 11px;
  font-weight: 700;
  flex-shrink: 0;
}
.or-st.st-a {
  color: var(--text-success);
}
.or-st.st-m {
  color: var(--interactive-accent);
}
.or-st.st-d {
  color: var(--text-error);
}
.or-st.st-c {
  color: var(--text-warning);
}
.or-path {
  font-family: var(--font-monospace);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.or-log {
  margin: 0;
  max-height: 190px;
  overflow: auto;
  padding: 8px 10px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  font-family: var(--font-monospace);
  font-size: 11px;
  line-height: 1.5;
  color: var(--text-muted);
  white-space: pre-wrap;
  word-break: break-word;
  user-select: text;
}
.or-foot {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  padding: 10px 16px;
  border-top: 1px solid var(--background-modifier-border);
}
.or-foot .emd-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  transition: background var(--anim-hover), transform var(--anim-press);
}
.or-foot .emd-btn:active {
  transform: scale(0.96);
}
@media (hover: none) {
  .or-x:active,
  .or-file-row:active,
  .or-foot .emd-btn:active {
    transform: none;
  }
}
</style>
