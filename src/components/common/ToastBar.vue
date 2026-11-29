<template>
  <div v-if="ui.toasts.length" class="ui-toast-stack" role="status" aria-live="polite">
    <TransitionGroup name="emd-fade">
      <div
        v-for="item in ui.toasts"
        :key="item.id"
        class="ui-toast"
        :class="'is-' + item.kind"
        @mouseenter="ui.pauseToast(item.id)"
        @mouseleave="ui.resumeToast(item.id)"
      >
        <Icon
          :name="item.kind === 'error' ? 'x' : item.kind === 'warning' ? 'alert-triangle' : item.kind === 'success' ? 'check' : 'clock'"
          :size="14"
          class="ui-toast-ic"
        />
        <span class="ui-toast-msg">{{ item.msg }}</span>
        <button
          v-if="item.detail"
          class="ui-toast-act"
          @click="ui.openReport(item.detail, item.id)"
        >
          查看明细
        </button>
        <button class="ui-toast-x" aria-label="关闭通知" @click="ui.dismissToast(item.id)">
          <Icon name="x" :size="12" />
        </button>
      </div>
    </TransitionGroup>
  </div>
</template>

<script setup lang="ts">
import Icon from "./Icon.vue";
import { useUiStore } from "../../stores/ui";

const ui = useUiStore();
</script>

<style scoped>
.ui-toast-stack {
  position: fixed;
  right: 14px;
  bottom: 34px;
  z-index: var(--z-toast);
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 6px;
  max-width: min(460px, calc(100vw - 28px));
  pointer-events: none;
}
.ui-toast {
  pointer-events: auto;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px 8px 12px;
  border: 1px solid var(--background-modifier-border);
  border-left: 3px solid var(--interactive-accent);
  border-radius: var(--radius-m);
  background: var(--background-secondary);
  color: var(--text-normal);
  font-size: var(--font-ui-size);
  line-height: 1.45;
  box-shadow: var(--shadow-l2);
}
.ui-toast.is-success {
  border-left-color: var(--text-success);
}
.ui-toast.is-warning {
  border-left-color: var(--text-warning);
}
.ui-toast.is-error {
  border-left-color: var(--text-error);
}
.ui-toast-ic {
  flex-shrink: 0;
  color: var(--interactive-accent);
}
.ui-toast.is-success .ui-toast-ic {
  color: var(--text-success);
}
.ui-toast.is-warning .ui-toast-ic {
  color: var(--text-warning);
}
.ui-toast.is-error .ui-toast-ic {
  color: var(--text-error);
}
.ui-toast-msg {
  flex: 1;
  min-width: 0;
  word-break: break-word;
}
.ui-toast-act {
  flex-shrink: 0;
  padding: 2px 7px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-accent);
  font-size: var(--font-ui-smaller);
  white-space: nowrap;
  transition: background var(--anim-hover), border-color var(--anim-hover), transform var(--anim-press);
}
.ui-toast-act:hover {
  background: var(--background-modifier-hover);
  border-color: var(--interactive-accent);
}
.ui-toast-act:active {
  transform: scale(0.95);
}
.ui-toast-x {
  flex-shrink: 0;
  width: 20px;
  height: 20px;
  border-radius: var(--radius-s);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-faint);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.ui-toast-x:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ui-toast-x:active {
  transform: scale(0.92);
}
@media (hover: none) {
  .ui-toast-act:active,
  .ui-toast-x:active {
    transform: none;
  }
}
</style>
