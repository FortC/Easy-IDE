import { defineStore } from "pinia";
import { api } from "../ipc/tauri";
import type { ProjectModel } from "../types";

/** 项目模型：打开工作区探测一次（类型/模块/任务槽/指纹文件） */
export const useProjectStore = defineStore("project", {
  state: () => ({
    model: null as ProjectModel | null,
    loaded: false,
    scanId: 0,
    error: "",
  }),
  getters: {
    /** 动作 → 探测建议命令（无则空串） */
    suggestOf: (s) => (action: string) => s.model?.suggests[action] ?? "",
    fingerprintFiles: (s) => s.model?.fingerprint_files ?? [],
  },
  actions: {
    async refresh() {
      const request = ++this.scanId;
      this.loaded = false;
      this.model = null;
      this.error = "";
      try {
        const snapshot = await api.projectDetect();
        if (request === this.scanId) this.model = snapshot;
      } catch (error) {
        if (request === this.scanId) this.error = String(error);
      } finally {
        if (request === this.scanId) this.loaded = true;
      }
    },
  },
});
