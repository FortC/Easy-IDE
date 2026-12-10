/**
 * B6：热部署编排状态层（核心编译/重启执行器按需懒加载自 lib/hotReloadRunner.ts，减少首屏包体）。
 */
import { defineStore } from "pinia";
import type { RunMode } from "../types";
import type { ManagedRunMeta } from "../lib/hotReloadRunner";

const DEBOUNCE_MS = 1500;
const SOURCE_RE = /\.(java|kt|xml|ya?ml|properties|[jt]sx?|vue|py|go|rs)$/i;
const JAVA_CMD_RE = /tomcat7?:run|jetty:run|spring-boot:|java -(jar|cp)|exec:java/i;
const IGNORE_DIR_RE = /(^|\/)(target|node_modules|dist|build|\.git|\.svn)\//i;

export interface HotReloadState {
  enabled: boolean;
  javaRestart: boolean;
  nodeHot: boolean;
  compiling: boolean;
  lastBuildOk: boolean | null;
  lastBuildMsg: string;
  generation: number;
  _managed: Record<number, ManagedRunMeta>;
  _pendingFiles: Set<string>;
  _timer: ReturnType<typeof setTimeout> | null;
}

export const useHotReloadStore = defineStore("hotReload", {
  state: (): HotReloadState => ({
    enabled: true,
    javaRestart: true,
    nodeHot: true,
    compiling: false,
    lastBuildOk: null,
    lastBuildMsg: "",
    generation: 0,
    _managed: {},
    _pendingFiles: new Set<string>(),
    _timer: null,
  }),

  getters: {
    managedCount: (s) => Object.keys(s._managed).length,
    hasJRebelManaged: (s) => Object.values(s._managed).some((m) => !!m.jrebel),
  },

  actions: {
    watch(
      runId: number,
      module: string | null,
      command: string,
      opts: { jrebel?: boolean; configId?: string; mode?: RunMode; deps?: string[] } = {},
    ) {
      if (!this.enabled || !this.javaRestart) return;
      if (!opts.jrebel && !JAVA_CMD_RE.test(command)) return;
      const norm = (s: string) => {
        const t = s.trim().replace(/\\/g, "/").replace(/^\/+|\/+$/g, "");
        return t === "" ? "." : t;
      };
      this._managed[runId] = {
        module: module ? norm(module) : "*",
        command,
        jrebel: opts.jrebel,
        configId: opts.configId,
        mode: opts.mode,
        deps: (opts.deps ?? []).map(norm),
      };
    },

    unwatch(runId: number) {
      delete this._managed[runId];
    },

    onCodeChanged(changed: string[]) {
      if (!this.enabled || !this.javaRestart || !Object.keys(this._managed).length) return;
      const src = changed.filter((r) => SOURCE_RE.test(r) && !IGNORE_DIR_RE.test(r));
      if (!src.length) return;
      this._schedule(src);
    },

    _schedule(files: string[]) {
      for (const f of files) this._pendingFiles.add(f);
      if (this._timer) clearTimeout(this._timer);
      this._timer = setTimeout(() => {
        this._timer = null;
        void import("../lib/hotReloadRunner").then((m) => m.drainAndRebuild(this));
      }, DEBOUNCE_MS);
    },

    dispose() {
      this.generation++;
      if (this._timer) clearTimeout(this._timer);
      this._timer = null;
      this._pendingFiles.clear();
      this._managed = {};
    },
  },
});
