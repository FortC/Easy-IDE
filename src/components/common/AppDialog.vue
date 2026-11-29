<template>
  <Teleport to="body">
    <div v-if="dlg" class="ad-backdrop" @mousedown.self="cancel">
      <div
        class="ad-modal"
        role="dialog"
        aria-modal="true"
        :aria-label="dlg.title"
      >
        <div class="ad-head">
          <span class="ad-title" :class="{ 'is-danger': dlg.danger }">
            <Icon v-if="dlg.danger" name="alert-triangle" :size="15" class="ad-warn-ico" />
            <span>{{ dlg.title }}</span>
          </span>
          <button class="ad-x" aria-label="关闭" @click="cancel">
            <Icon name="x" :size="14" />
          </button>
        </div>

        <div class="ad-body">
          <p v-if="dlg.message" class="ad-msg">{{ dlg.message }}</p>
          <input
            v-if="dlg.kind === 'prompt'"
            ref="inputRef"
            v-model="val"
            type="text"
            class="ad-input"
            :placeholder="dlg.placeholder || ''"
            @keydown.enter.prevent="submit"
          />
        </div>

        <div class="ad-foot">
          <button ref="cancelBtn" class="emd-btn" @click="cancel">{{ t("c.cancel") }}</button>
          <button
            ref="confirmBtn"
            class="emd-btn"
            :class="dlg.danger ? 'ad-btn-danger' : 'emd-btn-accent'"
            :disabled="dlg.kind === 'prompt' && !val.trim()"
            @click="submit"
          >
            {{ dlg.confirmText || t("c.confirm") }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { useUiStore } from "../../stores/ui";
import { t } from "../../i18n";

const ui = useUiStore();
const dlg = computed(() => ui.dialog);
const val = ref("");
const inputRef = ref<HTMLInputElement>();
const cancelBtn = ref<HTMLButtonElement>();
const confirmBtn = ref<HTMLButtonElement>();

watch(
  dlg,
  (d) => {
    if (!d) return;
    val.value = d.initial ?? "";
    void nextTick(() => {
      if (d.kind === "prompt") {
        inputRef.value?.focus();
        inputRef.value?.select();
      } else if (d.danger) {
        cancelBtn.value?.focus();
      } else {
        confirmBtn.value?.focus();
      }
    });
  },
  { immediate: true },
);

function submit() {
  const d = dlg.value;
  if (!d) return;
  if (d.kind === "prompt") {
    const trimmed = val.value.trim();
    if (!trimmed) return;
    ui.resolveDialog(trimmed);
  } else {
    ui.resolveDialog(true);
  }
}

function cancel() {
  const d = dlg.value;
  if (!d) return;
  ui.resolveDialog(d.kind === "prompt" ? null : false);
}

function onKeydown(e: KeyboardEvent) {
  if (!dlg.value) return;
  if (e.key === "Escape") {
    e.stopPropagation();
    e.preventDefault();
    cancel();
  } else if (e.key === "Enter" && dlg.value.kind === "confirm") {
    e.stopPropagation();
    e.preventDefault();
    submit();
  }
}

onMounted(() => document.addEventListener("keydown", onKeydown, true));
onBeforeUnmount(() => document.removeEventListener("keydown", onKeydown, true));
</script>

<style scoped>
.ad-backdrop {
  position: fixed;
  inset: 0;
  z-index: 1200;
  background: rgba(0, 0, 0, 0.56);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 20px;
  animation: ad-fade var(--dur-fast) var(--anim-ease-out);
}
@keyframes ad-fade {
  from {
    opacity: 0;
  }
}
.ad-modal {
  width: min(400px, 92vw);
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-l);
  box-shadow: var(--shadow-l2);
  display: flex;
  flex-direction: column;
  overflow: hidden;
  animation: ad-in var(--anim-enter);
}
@keyframes ad-in {
  from {
    opacity: 0;
    transform: translateY(-6px) scale(0.98);
  }
}
.ad-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 12px 16px;
  border-bottom: 1px solid var(--background-modifier-border);
}
.ad-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: var(--font-ui-medium);
  font-weight: 600;
  color: var(--text-normal);
}
.ad-warn-ico {
  color: var(--text-error);
  flex-shrink: 0;
}
.ad-x {
  width: 24px;
  height: 24px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.ad-x:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.ad-x:active {
  transform: scale(0.94);
}
.ad-body {
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.ad-msg {
  margin: 0;
  color: var(--text-muted);
  font-size: var(--font-ui-size);
  line-height: 1.6;
  white-space: pre-wrap;
  overflow-wrap: break-word;
}
.ad-input {
  width: 100%;
  height: 32px;
  padding: 0 10px;
  border-radius: var(--radius-s);
  border: 1px solid var(--background-modifier-border);
  background: var(--background-primary);
  color: var(--text-normal);
  font-size: var(--font-ui-size);
  transition: border-color var(--anim-hover);
}
.ad-input:focus {
  border-color: var(--interactive-accent);
}
.ad-foot {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  padding: 10px 16px;
  border-top: 1px solid var(--background-modifier-border);
}
.ad-btn-danger {
  background: var(--text-error);
  border-color: var(--text-error);
  color: var(--text-on-accent);
}
.ad-btn-danger:hover {
  opacity: 0.9;
}
.ad-foot .emd-btn:active:not(:disabled) {
  transform: scale(0.96);
}
@media (hover: none) {
  .ad-x:active,
  .ad-foot .emd-btn:active {
    transform: none;
  }
}
</style>
