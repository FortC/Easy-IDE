import { defineStore } from "pinia";
import { api } from "../ipc/tauri";
import { t, tf } from "../i18n";

let _syncBound = false;

/** 同步状态：进度事件来自 Rust 端 mcp_sync */
export const useSyncStore = defineStore("sync", {
  state: () => ({
    running: false,
    message: "",
    done: 0,
    total: 0,
    lastReport: "",
    lastError: "",
  }),
  actions: {
    async init() {
      if (_syncBound) return;
      _syncBound = true;
      await api.onMcpSyncProgress((p) => {
        this.running = true;
        this.message = p.message;
        this.done = p.done;
        this.total = p.total;
      });
      await api.onMcpSyncDone((r) => {
        this.running = false;
        this.lastReport = tf("sy.done", {
          u: r.uploaded.length,
          d: r.downloaded.length,
          e: r.errors.length,
          l: r.local_files,
          r: r.remote_files,
        });
        this.lastError = r.errors.length > 0 ? r.errors.slice(0, 5).join("\n") : "";
      });
      await api.onMcpSyncError((err) => {
        this.running = false;
        this.lastError = err;
        this.lastReport = t("sy.fail");
      });
    },
    async syncNow() {
      if (this.running) return;
      this.running = true;
      this.message = t("sy.connecting");
      this.lastError = "";
      try {
        await api.mcpSync();
      } catch (e) {
        this.running = false;
        this.lastError = String(e);
        this.lastReport = t("sy.fail");
      }
    },
  },
});
