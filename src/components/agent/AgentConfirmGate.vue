<template>
  <!-- 文件修改提案（edit_file / write_file 确认门） -->
  <div v-if="agent.pendingEdit" class="ag-confirm ag-edit-confirm">
    <div class="ag-confirm-title">{{ t("ag.confirmEdit") }}</div>
    <div class="ag-confirm-path">{{ agent.pendingEdit.path }}</div>
    <div class="ag-confirm-thought">{{ agent.pendingEdit.description }}</div>
    <div class="ag-edit-diff">
      <DiffView :diff="agent.pendingEdit.diff" :path="agent.pendingEdit.path" />
    </div>
    <div class="ag-confirm-actions">
      <button class="emd-btn emd-btn-accent" @click="agent.resolveEdit(true)">
        {{ t("ag.applyEdit") }}
      </button>
      <button class="emd-btn" @click="agent.resolveEdit(false)">
        {{ t("ag.deny") }}
      </button>
    </div>
  </div>
  <!-- 命令执行确认门（run_command） -->
  <div v-else-if="agent.pendingCommand" class="ag-confirm">
    <div class="ag-confirm-title">{{ t("ag.confirmRun") }}</div>
    <div class="ag-confirm-thought">{{ agent.pendingCommand.thought }}</div>
    <pre class="ag-confirm-cmd">{{ agent.pendingCommand.command }}</pre>
    <div class="ag-confirm-actions">
      <button class="emd-btn emd-btn-accent" @click="agent.resolveCommand(true)">
        {{ t("ag.allow") }}
      </button>
      <button class="emd-btn" @click="agent.resolveCommand(false)">
        {{ t("ag.deny") }}
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { defineAsyncComponent } from "vue";
import { useAgentStore } from "../../stores/agent";
import { t } from "../../i18n";

const DiffView = defineAsyncComponent(() => import("../common/DiffView.vue"));
const agent = useAgentStore();
</script>

<style scoped>
.ag-edit-confirm {
  max-height: 70vh;
}
.ag-confirm-path {
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  color: var(--text-normal);
  background: var(--background-secondary);
  border-radius: var(--radius-s);
  padding: 4px 8px;
}
.ag-edit-diff {
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-s);
  height: 320px;
  overflow: hidden;
}
.ag-confirm {
  border: 1px solid var(--interactive-accent);
  border-radius: var(--radius-m);
  padding: 10px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  background: var(--background-primary);
  animation: ag-confirm-in var(--dur-base) var(--anim-ease-out);
}
@keyframes ag-confirm-in {
  from {
    opacity: 0;
    transform: translateY(8px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}
.ag-confirm-title {
  font-weight: 600;
  color: var(--text-normal);
}
.ag-confirm-thought {
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
}
.ag-confirm-cmd {
  font-family: var(--font-mono);
  font-size: var(--font-ui-smaller);
  background: var(--background-secondary);
  border-radius: var(--radius-s);
  padding: 8px;
  white-space: pre-wrap;
  overflow-wrap: break-word;
}
.ag-confirm-actions {
  display: flex;
  gap: 8px;
  justify-content: flex-end;
}
</style>
