/**
 * 仿 IntelliJ IDEA「小锤子」快速构建（Ctrl+F9）：
 * - 先保存全部已修改标签页
 * - 后端：仅对变更模块或当前运行模块执行增量 compile / resources:resources，更新 target/classes（不杀进程、不重启，配合 JRebel / DevTools / 热替换立即生效）
 * - 静态 Webapp：同步 src/main/webapp 与 target/classes 到已展开的 WAR 目录（毫秒级生效，刷新浏览器即见）
 * - 独立前端：若无 dev 热更新服务运行，自动执行对应 package.json 的 build（不影响正在运行的后端）
 */

import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { api } from "../ipc/tauri";
import { useEditorStore } from "../stores/editor";
import { useConsoleStore } from "../stores/console";
import { useRunConfigStore } from "../stores/runConfigs";
import { useVaultStore } from "../stores/vault";
import { useUiStore } from "../stores/ui";
import type { BuildTarget } from "../types";

export type QuickBuildMode = "auto" | "backend" | "frontend" | "all";

export const quickBuilding = ref(false);

interface HotSyncResult {
  webapp_files: number;
  class_files: number;
  targets: string[];
}

const FRONTEND_EXT_RE = /\.(vue|tsx?|jsx?|css|scss|less|html?|jsp|ftl|svg|png|jpe?g|gif|webp)$/i;
const JAVA_CODE_RE = /\.(java|kt|groovy|scala)$/i;
const JAVA_RES_RE = /\.(xml|properties|ya?ml|sql|txt|json)$/i;

function normDir(d: string): string {
  const s = d.trim().replace(/\\/g, "/").replace(/^\/+|\/+$/g, "");
  return s === "." ? "" : s;
}

function deepestModuleOf(filePath: string, modDirs: string[]): string | null {
  const norm = filePath.replace(/\\/g, "/").replace(/^\/+/, "");
  let best: string | null = null;
  for (const raw of modDirs) {
    const m = normDir(raw);
    if (!m) continue;
    if (norm === m || norm.startsWith(m + "/")) {
      if (best === null || m.length > best.length) best = m;
    }
  }
  if (best !== null) return best;
  return modDirs.some((d) => normDir(d) === "") ? "" : null;
}

async function saveAllDirtyTabs(): Promise<number> {
  const editor = useEditorStore();
  editor.flushLiveEditor();
  let saved = 0;
  for (const tab of [...editor.tabs]) {
    if (editor.tabDirty(tab)) {
      await editor.save(tab);
      saved++;
    }
  }
  return saved;
}

export async function quickHotBuild(mode: QuickBuildMode = "auto"): Promise<boolean> {
  if (quickBuilding.value) {
    useUiStore().notify("正在快速构建中，请稍候…", "info");
    return false;
  }

  const ui = useUiStore();
  const editor = useEditorStore();
  const vault = useVaultStore();
  const consoleStore = useConsoleStore();
  const runConfigs = useRunConfigStore();

  quickBuilding.value = true;
  const t0 = performance.now();
  const modeLabel =
    mode === "backend"
      ? "快速编译后端"
      : mode === "frontend"
        ? "快速构建前端"
        : mode === "all"
          ? "全量增量构建"
          : "快速构建";
  ui.busyTask = `正在${modeLabel}（免重启）…`;

  const logs: string[] = [];
  const summaryBits: string[] = [];
  let hadError = false;

  try {
    const savedCount = await saveAllDirtyTabs();
    if (savedCount > 0) logs.push(`[保存] 已保存 ${savedCount} 个修改中的标签页`);

    const changedPaths = Object.keys(vault.vcsFiles);
    const activePath = editor.activePath || "";
    const focusPaths = activePath ? [...new Set([activePath, ...changedPaths])] : changedPaths;

    // 1. 探测 Maven 后端模块与前端 package.json 目标
    const [wsMods, feTargets] = await Promise.all([
      api.runConfigsScanModules().catch(() => []),
      invoke<BuildTarget[]>("build_list_frontend_targets").catch(() => [] as BuildTarget[]),
    ]);
    const mavenModDirs = wsMods.map((m) => normDir(m.rel_path));
    if (!mavenModDirs.length) {
      const detected = await api.buildDetect(activePath || null).catch(() => []);
      for (const b of detected) {
        if (b.kind === "maven") mavenModDirs.push(normDir(b.dir));
      }
    }

    // 2. 确定需要编译的后端 Maven 模块（绝不重启已有服务！）
    const backendTargets = new Map<string, "compile" | "resources">();
    if (mode !== "frontend" && mavenModDirs.length > 0) {
      if (mode === "all") {
        // 全量模式优先构建根聚合 pom（若存在），否则逐模块 compile
        if (mavenModDirs.includes("")) {
          backendTargets.set("", "compile");
        } else {
          for (const d of mavenModDirs) backendTargets.set(d, "compile");
        }
      } else {
        // auto / backend：找出有 Java/资源改动的模块；若未命中则回落当前文件模块或当前选中运行配置模块
        for (const p of focusPaths) {
          if (p.includes("/src/main/webapp/")) continue; // 静态 webapp 走热同步，无需重编译 Java
          const isJava = JAVA_CODE_RE.test(p);
          const isRes = JAVA_RES_RE.test(p) && !p.endsWith("pom.xml");
          if (!isJava && !isRes && mode !== "backend") continue;
          const m = deepestModuleOf(p, mavenModDirs);
          if (m !== null) {
            const prev = backendTargets.get(m);
            if (isJava || !prev) backendTargets.set(m, isJava ? "compile" : "resources");
          }
        }
        if (backendTargets.size === 0 && (mode === "backend" || !feTargets.length)) {
          const selDir = runConfigs.selected?.working_dir
            ? normDir(runConfigs.selected.working_dir)
            : null;
          const fallback =
            (activePath ? deepestModuleOf(activePath, mavenModDirs) : null) ??
            (selDir !== null && mavenModDirs.includes(selDir) ? selDir : null) ??
            mavenModDirs[0];
          if (fallback !== undefined && fallback !== null) {
            backendTargets.set(fallback, "compile");
          }
        }
      }
    }

    // 3. 先执行后端快速编译（mvn -q -B compile / resources:resources）
    let compiledMods = 0;
    for (const [modDir, kind] of backendTargets) {
      const label = modDir ? modDir.split("/").pop() || modDir : "根模块";
      const goal = kind === "compile" ? "-q -B compile" : "-q -B resources:resources";
      ui.busyTask = `正在编译后端 ${label}（免重启）…`;
      logs.push(`[后端] ${label} → mvn ${goal}`);
      try {
        const spawned = await api.buildGoalRun({
          kind: "maven",
          dir: modDir,
          goal,
          custom: true,
        });
        consoleStore.trackSpawned(spawned.id, spawned.command, {
          pid: spawned.pid,
          label: `快速构建 · ${label}`,
        });
        const exit = await consoleStore.waitExit(spawned.id);
        if (exit.code !== 0) {
          hadError = true;
          logs.push(`[失败] ${label} 编译退出码 ${exit.code ?? -1}`);
          break;
        }
        compiledMods++;
        logs.push(`[完成] ${label} 编译通过，target/classes 已刷新`);
      } catch (e) {
        hadError = true;
        logs.push(`[异常] ${label}：${String(e)}`);
        break;
      }
    }
    if (compiledMods > 0) {
      summaryBits.push(`后端编译 ${compiledMods} 个模块`);
    }

    // 4. 同步 src/main/webapp 前端静态文件 + target/classes 到已展开 WAR 目录（毫秒级热生效）
    if (!hadError && mavenModDirs.length > 0) {
      ui.busyTask = "正在同步热部署资源与类文件…";
      try {
        const syncRes = await invoke<HotSyncResult>("quick_sync_hot_assets", {
          moduleDirs: [...new Set([...backendTargets.keys(), ...mavenModDirs])],
          includeClasses: mode !== "frontend",
        });
        if (syncRes.webapp_files > 0) {
          summaryBits.push(`同步 ${syncRes.webapp_files} 个静态资源`);
          logs.push(`[热同步] Webapp 静态资源 ${syncRes.webapp_files} 个 → ${syncRes.targets.join("、")}`);
        }
        if (syncRes.class_files > 0) {
          summaryBits.push(`热更新 ${syncRes.class_files} 个类文件`);
          logs.push(`[热同步] WEB-INF/classes ${syncRes.class_files} 个`);
        }
      } catch (e) {
        logs.push(`[热同步跳过] ${String(e)}`);
      }
    }

    // 5. 独立 Node/Vite 前端项目构建（若 dev server 已在跑则走 HMR，不重复打包）
    if (!hadError && mode !== "backend" && feTargets.length > 0) {
      const hasRunningFeDev = consoleStore.running.some((r) =>
        /\b(vite|webpack|next|nuxt|vue-cli-service|npm\s+run\s+dev|pnpm\s+dev|yarn\s+dev)\b/i.test(
          r.command,
        ),
      );
      if (hasRunningFeDev && mode === "auto") {
        summaryBits.push("前端 HMR 热更新运行中");
        logs.push("[前端] 检测到前端开发服务运行中，保存已自动触发 HMR 热更新");
      } else {
        const pickedFe = feTargets.filter((ft) => {
          if (mode === "frontend" || mode === "all") return true;
          const prefix = ft.dir ? ft.dir + "/" : "";
          return focusPaths.some(
            (p) => FRONTEND_EXT_RE.test(p) && (!prefix || p.startsWith(prefix)),
          );
        });
        let builtFe = 0;
        for (const ft of pickedFe) {
          const feName = ft.name || "前端";
          ui.busyTask = `正在构建前端 ${feName}…`;
          logs.push(`[前端] ${feName} → ${ft.pm} run build`);
          try {
            const spawned = await api.buildGoalRun({
              kind: "npm",
              dir: ft.dir,
              goal: "build",
              custom: false,
            });
            consoleStore.trackSpawned(spawned.id, spawned.command, {
              pid: spawned.pid,
              label: `前端构建 · ${feName}`,
            });
            const exit = await consoleStore.waitExit(spawned.id);
            if (exit.code !== 0) {
              hadError = true;
              logs.push(`[失败] 前端 ${feName} 构建退出码 ${exit.code ?? -1}`);
              break;
            }
            builtFe++;
            logs.push(`[完成] 前端 ${feName} 构建成功`);
          } catch (e) {
            hadError = true;
            logs.push(`[异常] 前端 ${feName}：${String(e)}`);
            break;
          }
        }
        if (builtFe > 0) summaryBits.push(`前端构建 ${builtFe} 个项目`);
      }
    }

    const durationMs = Math.round(performance.now() - t0);
    const durStr = durationMs >= 1000 ? `${(durationMs / 1000).toFixed(1)}s` : `${durationMs}ms`;

    if (hadError) {
      ui.consoleTab = "output";
      ui.consoleVisible = true;
      const msg = `${modeLabel}失败（${durStr}），已保持运行中服务不中断`;
      ui.notify(msg, "error", {
        detail: {
          title: modeLabel,
          summary: msg,
          kind: "error",
          output: logs.join("\n"),
          durationMs,
        },
      });
      return false;
    }

    if (summaryBits.length === 0) {
      const msg =
        savedCount > 0
          ? `已保存 ${savedCount} 个文件，资源已是最新（${durStr}）`
          : `未检测到需要重新构建的改动（${durStr}）`;
      ui.notify(msg, "success");
      return true;
    }

    const msg = `${modeLabel}完成（${durStr}）：${summaryBits.join(" · ")}，无需重启已生效`;
    ui.notify(msg, "success", {
      detail: {
        title: `${modeLabel}（免重启热生效）`,
        summary: msg,
        kind: "success",
        output: logs.join("\n"),
        durationMs,
      },
    });
    return true;
  } finally {
    quickBuilding.value = false;
    ui.busyTask = "";
  }
}
