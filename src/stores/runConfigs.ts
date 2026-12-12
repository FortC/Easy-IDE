import { defineStore } from "pinia";
import { api } from "../ipc/tauri";
import type { JRebelInfo, JdkItem, RunConfig, RunMode, WorkspaceMavenModule } from "../types";
import { useConsoleStore } from "./console";
import { useUiStore } from "./ui";
import { useVaultStore } from "./vault";

export function runConfigActionKey(id: string, workspace: string): string {
  return `rc:${JSON.stringify([workspace.replace(/\\/g, "/").replace(/\/+$/, ""), id])}`;
}

function normalizeConfig(c: RunConfig): RunConfig {
  return {
    ...c,
    properties: { ...(c.properties ?? {}) },
    resolve_workspace_artifacts: c.resolve_workspace_artifacts ?? true,
    env: { ...(c.env ?? {}) },
  };
}

export const useRunConfigStore = defineStore("runConfigs", {
  state: () => ({
    configs: [] as RunConfig[],
    selectedId: "" as string,
    /** 每个配置最近一次执行的模式（重启时沿用同一模式，如 jrebel_debug） */
    lastMode: {} as Record<string, RunMode>,
    dialogOpen: false,
    loaded: false,
    jdks: [] as JdkItem[],
    jdksLoaded: false,
    jrebel: null as JRebelInfo | null,
    modules: [] as WorkspaceMavenModule[],
    modulesScanning: false,
    moduleRequest: 0,
    configRequest: 0,
  }),
  getters: {
    selected(s): RunConfig | null {
      return s.configs.find((c) => c.id === s.selectedId) ?? s.configs[0] ?? null;
    },
    jrebelAvailable(s): boolean {
      return !!s.jrebel?.found;
    },
  },
  actions: {
    async load() {
      const request = ++this.configRequest;
      try {
        const res = await api.runConfigsList();
        if (request !== this.configRequest) return;
        this.configs = (res.configs ?? []).map(normalizeConfig);
        this.selectedId =
          res.selected_id && this.configs.some((c) => c.id === res.selected_id)
            ? res.selected_id
            : this.configs[0]?.id ?? "";
        this.loaded = true;
      } catch {
        if (request !== this.configRequest) return;
        this.configs = [];
        this.selectedId = "";
      }
      if (!this.jrebel) {
        void this.detectJRebel();
      }
    },
    async detectJRebel(prefer?: string | null) {
      try {
        this.jrebel = await api.toolchainDetectJRebel(prefer ?? null);
      } catch {
        this.jrebel = null;
      }
    },
    async scanModules() {
      const request = ++this.moduleRequest;
      this.modulesScanning = true;
      try {
        const modules = await api.runConfigsScanModules();
        if (request === this.moduleRequest) this.modules = modules;
      } catch {
        if (request === this.moduleRequest) this.modules = [];
      } finally {
        if (request === this.moduleRequest) this.modulesScanning = false;
      }
    },
    async loadEnvChoices(force = false) {
      const tasks: Promise<void>[] = [];
      if (force || !this.jdksLoaded) {
        tasks.push(
          api
            .toolchainListJdks()
            .then((list) => {
              this.jdks = list;
              this.jdksLoaded = true;
            })
            .catch(() => undefined),
        );
      }
      tasks.push(this.detectJRebel());
      tasks.push(this.scanModules());
      await Promise.all(tasks);
    },
    openDialog(selectId?: string) {
      if (selectId) this.selectedId = selectId;
      this.dialogOpen = true;
      void this.loadEnvChoices();
    },
    async select(id: string) {
      this.selectedId = id;
      await api.runConfigsSave(this.configs, this.selectedId).catch(() => undefined);
    },
    async saveAll(configs: RunConfig[], selectedId?: string) {
      const normalized = configs.map(normalizeConfig);
      const sel =
        selectedId && normalized.some((c) => c.id === selectedId)
          ? selectedId
          : normalized[0]?.id ?? "";
      await api.runConfigsSave(normalized, sel);
      this.configs = normalized;
      this.selectedId = sel;
    },
    async importFromIdea(): Promise<number> {
      const found = (await api.runConfigsImportIdea()).map(normalizeConfig);
      if (!found.length) return 0;
      const existingKeys = new Set(
        this.configs.map((c) => `${c.name}|${c.working_dir}|${c.command}`),
      );
      const fresh = found.filter(
        (c) => !existingKeys.has(`${c.name}|${c.working_dir}|${c.command}`),
      );
      if (!fresh.length) return 0;
      const merged = [...this.configs, ...fresh];
      const nextSel = this.selectedId || fresh[0].id;
      await this.saveAll(merged, nextSel);
      return fresh.length;
    },
    /** 执行指定配置（支持 run / debug / jrebel / jrebel_debug） */
    async execute(id: string, mode: RunMode): Promise<{ ok: boolean; message: string }> {
      const cfg = this.configs.find((c) => c.id === id);
      if (!cfg) return { ok: false, message: "未找到对应的运行配置" };
      const consoleStore = useConsoleStore();
      const ui = useUiStore();
      const workspace = useVaultStore().root;
      const actionKey = runConfigActionKey(id, workspace);

      // 若该配置已有进程在运行，先平滑停止旧进程避免端口冲突
      const existing = consoleStore.activeOf(actionKey);
      if (existing) {
        consoleStore.stop(existing.id);
        await consoleStore.waitExit(existing.id, 5000);
      }
      if (useVaultStore().root !== workspace) {
        return { ok: false, message: "项目已切换，已取消启动" };
      }

      try {
        const res = await api.runConfigExecute(id, mode);
        this.lastMode[id] = mode;
        const modeTag =
          mode === "jrebel_debug"
            ? "JRebel Debug"
            : mode === "jrebel"
              ? "JRebel"
              : mode === "debug"
                ? "Debug"
                : "";
        const label = modeTag ? `${res.label} (${modeTag})` : res.label;
        consoleStore.trackSpawned(res.id, res.command, {
          action: actionKey,
          background: res.background,
          readyPattern: res.ready_pattern ?? undefined,
          pid: res.pid,
          label,
        });
        if (cfg.open_console) {
          ui.consoleTab = "output";
          ui.consoleVisible = true;
        }
        // 长驻服务接入热部署编排：传入 workspace_deps 支持跨包/多模块源码修改热替换
        if (res.background && useVaultStore().root === workspace) {
          const { useHotReloadStore } = await import("./hotReload");
          if (useVaultStore().root === workspace) {
            useHotReloadStore().watch(res.id, res.working_dir || ".", res.command, {
              jrebel: res.jrebel_active,
              configId: id,
              mode,
              deps: res.workspace_deps ?? [],
            });
          }
        }
        const depNote =
          res.workspace_deps && res.workspace_deps.length > 0
            ? `，已联动 ${res.workspace_deps.length} 个工作区依赖`
            : "";
        const preferredDebugPort = cfg.debug_port || 5005;
        const portNote = res.debug_port && res.debug_port !== preferredDebugPort
          ? `，原调试端口 ${preferredDebugPort} 已占用，已使用 ${res.debug_port}`
          : "";
        const tip = res.jrebel_active
          ? res.debug_port
            ? `JRebel Debug 已启动（PID ${res.pid}，JDWP ${res.debug_port}${portNote}${depNote}）`
            : `JRebel 已启动（PID ${res.pid}${depNote}，改代码自动热替换无需重启）`
          : res.debug_port
            ? `调试已启动（PID ${res.pid}，JDWP ${res.debug_port}${portNote}${depNote}）`
            : `已启动 PID ${res.pid}${depNote}`;
        ui.notify(tip, "success");
        return { ok: true, message: tip };
      } catch (e) {
        const msg = String(e);
        ui.notify(msg, "error");
        return { ok: false, message: msg };
      }
    },
    reset() {
      this.moduleRequest++;
      this.configRequest++;
      this.modulesScanning = false;
      this.configs = [];
      this.selectedId = "";
      this.lastMode = {};
      this.loaded = false;
      this.dialogOpen = false;
      this.modules = [];
    },
  },
});
