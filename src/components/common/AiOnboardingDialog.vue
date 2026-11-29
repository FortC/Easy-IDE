<template>
  <transition name="emd-fade">
    <div class="emd-modal-bg" @click.self="emit('close', false)">
      <div class="emd-modal ao-modal" role="dialog" aria-modal="true" aria-label="接入 AI 提示">
        <div class="ao-head">
          <div class="ao-icon-wrap">
            <Icon name="zap" :size="18" />
          </div>
          <div class="ao-head-txt">
            <div class="ao-title">接入 AI，解锁 EasyIDE 完整体验</div>
            <div class="ao-sub">当前尚未配置 AI 接口或本地模型，配置后可立即可用：</div>
          </div>
          <button class="ao-x" title="关闭" @click="emit('close', false)">
            <Icon name="x" :size="14" />
          </button>
        </div>

        <div class="ao-list">
          <div class="ao-row">
            <Icon name="code" :size="15" class="ao-row-ic" />
            <div>
              <div class="ao-row-t">行内代码预测补全</div>
              <div class="ao-row-d">人工改代码时自动推测后续编写，按 Tab 一键采纳</div>
            </div>
          </div>
          <div class="ao-row">
            <Icon name="terminal" :size="15" class="ao-row-ic" />
            <div>
              <div class="ao-row-t">右侧 Agent 协作与报错诊断</div>
              <div class="ao-row-d">解读代码、生成 Diff 修改提案、分析控制台堆栈报错</div>
            </div>
          </div>
          <div class="ao-row">
            <Icon name="book" :size="15" class="ao-row-ic" />
            <div>
              <div class="ao-row-t">文档与笔记整理</div>
              <div class="ao-row-d">Markdown 文档自动分类归档、总结提炼、生成标签与大纲</div>
            </div>
          </div>
        </div>

        <div class="ao-note">
          支持 OpenAI / Anthropic 官方与兼容中转（可一键读取本机环境变量），或本地 Ollama 离线模型；API Key 仅保存在本机。
        </div>

        <div class="ao-actions">
          <button class="ao-mute" @click="emit('close', true)">不再提示</button>
          <div class="ao-spacer" />
          <button class="emd-btn" @click="emit('close', false)">稍后再说</button>
          <button class="emd-btn emd-btn-accent" @click="goConfig">
            <Icon name="sliders" :size="12" /> 立即配置 AI
          </button>
        </div>
      </div>
    </div>
  </transition>
</template>

<script setup lang="ts">
import { onMounted, onUnmounted } from "vue";
import Icon from "./Icon.vue";
import { useUiStore } from "../../stores/ui";

const emit = defineEmits<{ close: [neverAgain: boolean] }>();
const ui = useUiStore();

function goConfig() {
  emit("close", false);
  ui.openSettings("ai");
}

function onEsc(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.preventDefault();
    emit("close", false);
  }
}

onMounted(() => window.addEventListener("keydown", onEsc));
onUnmounted(() => window.removeEventListener("keydown", onEsc));
</script>

<style scoped>
.ao-modal {
  width: 452px;
  max-width: 92vw;
  padding: 18px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.ao-head {
  display: flex;
  align-items: flex-start;
  gap: 10px;
}
.ao-icon-wrap {
  width: 34px;
  height: 34px;
  border-radius: var(--radius-m);
  background: var(--interactive-accent-hover-alt);
  color: var(--interactive-accent);
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
}
.ao-head-txt {
  flex: 1;
  min-width: 0;
}
.ao-title {
  font-size: var(--font-ui-medium);
  font-weight: 600;
  color: var(--text-normal);
  line-height: 1.35;
}
.ao-sub {
  margin-top: 3px;
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
}
.ao-x {
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-faint);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.ao-x:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ao-x:active {
  transform: scale(0.94);
}
.ao-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px;
  border-radius: var(--radius-m);
  background: var(--background-primary);
  border: 1px solid var(--background-modifier-border);
}
.ao-row {
  display: flex;
  align-items: flex-start;
  gap: 9px;
}
.ao-row-ic {
  color: var(--text-accent);
  margin-top: 2px;
  flex-shrink: 0;
}
.ao-row-t {
  font-size: var(--font-ui-size);
  font-weight: 600;
  color: var(--text-normal);
}
.ao-row-d {
  font-size: var(--font-ui-smaller);
  color: var(--text-muted);
  margin-top: 1px;
}
.ao-note {
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
  line-height: 1.55;
}
.ao-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}
.ao-spacer {
  flex: 1;
}
.ao-mute {
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
  padding: 4px 6px;
  border-radius: var(--radius-s);
  transition: color var(--anim-hover), background var(--anim-hover), transform var(--anim-press);
}
.ao-mute:hover {
  color: var(--text-muted);
  background: var(--background-modifier-hover);
}
.ao-mute:active {
  transform: scale(0.96);
}
@media (hover: none) {
  .ao-x:active,
  .ao-mute:active {
    transform: none;
  }
}
</style>
