/**
 * B6 热部署编排核心执行器（按需懒加载：仅在有受控 Java 进程且源码变更触发重建时拉取，移出首屏主包）。
 */
import { api } from "../ipc/tauri";
import type { PomModuleNode, RunMode } from "../types";
import { useConsoleStore } from "../stores/console";
import { useUiStore } from "../stores/ui";

export interface ManagedRunMeta {
  module: string;
  command: string;
  jrebel?: boolean;
  configId?: string;
  mode?: RunMode;
  deps?: string[];
}

export interface HotReloadStoreLike {
  compiling: boolean;
  generation: number;
  lastBuildOk: boolean | null;
  lastBuildMsg: string;
  _managed: Record<number, ManagedRunMeta>;
  _pendingFiles: Set<string>;
  _schedule: (files: string[]) => void;
  watch: (
    runId: number,
    module: string | null,
    command: string,
    opts?: { jrebel?: boolean; configId?: string; mode?: RunMode; deps?: string[] },
  ) => void;
  unwatch: (runId: number) => void;
}

/** 从变更文件路径推出所属 Maven 模块：取命中的最深模块前缀 */
function moduleOf(rel: string, modPaths: string[]): string | null {
  let best: string | null = null;
  for (const raw of modPaths) {
    const p = raw === "" || raw === "." ? "." : raw.replace(/\\/g, "/").replace(/^\/+|\/+$/g, "");
    if (p === ".") continue;
    const hit = rel.startsWith(p + "/");
    if (hit && (best === null || p.length > best.length)) best = p;
  }
  if (best) return best;
  return modPaths.some((p) => p === "" || p === ".") ? "." : null;
}

export async function drainAndRebuild(store: HotReloadStoreLike): Promise<void> {
  const consoleStore = useConsoleStore();
  const ui = useUiStore();
  const generation = store.generation;
  const entries = Object.entries(store._managed);
  if (!entries.length) {
    store._pendingFiles.clear();
    return;
  }
  if (store.compiling) {
    store._schedule([]);
    return;
  }
  const files = [...store._pendingFiles];
  store._pendingFiles.clear();
  if (!files.length) return;

  let modPaths: string[] = [];
  try {
    const wsMods = await api.runConfigsScanModules();
    modPaths = wsMods.map((m) => m.rel_path || ".");
  } catch {
    modPaths = [];
  }
  if (!modPaths.length) {
    try {
      const tree: PomModuleNode[] = await api.mavenModuleTree();
      modPaths = tree.map((m) => m.rel_path);
    } catch {
      return;
    }
  }
  if (store.generation !== generation) return;

  const byModule = new Map<string, string[]>();
  for (const f of files) {
    const m = moduleOf(f, modPaths);
    if (!m) continue;
    const arr = byModule.get(m) ?? [];
    arr.push(f);
    byModule.set(m, arr);
  }
  if (!byModule.size) return;

  store.compiling = true;
  try {
    for (const [module, mods] of byModule) {
      if (store.generation !== generation) return;
      const matched = entries.filter(
        ([, v]) => v.module === module || v.module === "*" || !!v.deps?.includes(module),
      );
      if (!matched.length) continue;
      const runIds = matched.map(([k]) => Number(k));
      const isDepOfNonJRebel = matched.some(
        ([, v]) => !v.jrebel && v.module !== module && !!v.deps?.includes(module),
      );
      await compileThenRestart(store, module, mods, runIds, isDepOfNonJRebel, consoleStore, ui, generation);
    }
  } finally {
    store.compiling = false;
    if (store._pendingFiles.size > 0) {
      store._schedule([]);
    }
  }
}

async function compileThenRestart(
  store: HotReloadStoreLike,
  module: string,
  files: string[],
  runIds: number[],
  isDepOfNonJRebel: boolean,
  consoleStore: ReturnType<typeof useConsoleStore>,
  ui: ReturnType<typeof useUiStore>,
  generation: number,
) {
  if (store.generation !== generation) return;
  const hasCompiledSrc = files.some((f) => /\.(java|kt)$/i.test(f));
  const goal = isDepOfNonJRebel
    ? "install -DskipTests -Dmaven.javadoc.skip=true -Dmaven.source.skip=true"
    : hasCompiledSrc
      ? "compile"
      : "resources:resources";
  let code: number | null = null;
  try {
    const spawned = await api.buildGoalRun({
      kind: "maven",
      dir: module === "." ? "" : module,
      goal: `-q -B ${goal}`,
      custom: true,
    });
    consoleStore.trackSpawned(spawned.id, spawned.command, { pid: spawned.pid });
    code = (await consoleStore.waitExit(spawned.id)).code;
  } catch (e) {
    if (store.generation !== generation) return;
    store.lastBuildOk = false;
    store.lastBuildMsg = String(e);
    ui.notify(store.lastBuildMsg, "error");
    return;
  }
  if (store.generation !== generation) return;

  if (code !== 0) {
    store.lastBuildOk = false;
    store.lastBuildMsg = `编译失败（${files.length} 个文件），已保持旧进程运行`;
    ui.notify(store.lastBuildMsg, "error");
    return;
  }

  store.lastBuildOk = true;
  const jrebelIds = runIds.filter((id) => !!store._managed[id]?.jrebel);
  const restartIds = runIds.filter((id) => !store._managed[id]?.jrebel);

  if (jrebelIds.length > 0 && restartIds.length === 0) {
    store.lastBuildMsg = `编译完成（${files.length} 个文件），JRebel 已自动热加载`;
    ui.notify(store.lastBuildMsg, "success");
    return;
  }

  store.lastBuildMsg =
    jrebelIds.length > 0 ? "JRebel 已热加载，正在重启普通服务" : "编译通过，正在重启";
  for (const id of restartIds) {
    if (store.generation !== generation) return;
    const run = consoleStore.runs.find((r) => r.id === id);
    if (!run) continue;
    const meta = store._managed[id];
    const bound = meta?.module ?? module;
    if (meta?.configId) {
      store.unwatch(id);
      const { useRunConfigStore } = await import("../stores/runConfigs");
      if (store.generation !== generation) return;
      await useRunConfigStore().execute(meta.configId, meta.mode ?? "run");
      continue;
    }
    consoleStore.stop(id);
    await consoleStore.waitExit(id);
    if (store.generation !== generation) return;
    store.unwatch(id);
    try {
      const fresh = await consoleStore.spawn(run.command, {
        action: run.action,
        label: run.label,
        background: true,
        readyPattern: run.readyPattern,
      });
      store.watch(fresh.id, bound, run.command);
    } catch (e) {
      ui.notify(`重启失败：${e}`, "error");
      return;
    }
  }
  ui.notify(store.lastBuildMsg, "success");
}
