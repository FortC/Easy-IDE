/**
 * EasyIDE 本地自动化桥接前端执行器（懒加载：零首屏 JS/CSS 占用）。
 * 接收 Rust 桥接线程转发的 `cli-bridge-req`，调用现有 Pinia store 完成 IDE 界面自动化操作，
 * 并通过 `cli_bridge_reply` 回传结构化 JSON 结果。
 */
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api } from "../ipc/tauri";
import { useEditorStore } from "../stores/editor";
import { useVaultStore } from "../stores/vault";
import { useUiStore } from "../stores/ui";
import { useConsoleStore } from "../stores/console";
import { useAgentStore } from "../stores/agent";
import type { RunMode } from "../types";

interface BridgeReq {
  req_id: number;
  method: string;
  params: Record<string, unknown>;
}

let unlisten: UnlistenFn | null = null;
let initialized = false;

async function handleBridgeReq(method: string, params: Record<string, unknown>): Promise<unknown> {
  const editor = useEditorStore();
  const vault = useVaultStore();
  const ui = useUiStore();
  const consoleStore = useConsoleStore();

  switch (method) {
    case "ide.context": {
      const dirtyTabs = editor.tabs.filter((p) => editor.tabDirty(p));
      const problems: { loc: string; msg: string; file?: string; line?: number }[] = [];
      for (const run of consoleStore.runs) {
        for (const p of run.problems) {
          problems.push(p);
          if (problems.length >= 100) break;
        }
        if (problems.length >= 100) break;
      }
      return {
        opened: vault.opened,
        root: vault.root,
        vcs_kind: vault.vcsKind,
        vcs_branch: vault.vcsBranch,
        active_path: editor.activePath,
        open_tabs: [...editor.tabs],
        dirty_tabs: dirtyTabs,
        cursor: {
          line: editor.cursorLine,
          col: editor.cursorCol,
          selection_chars: editor.selectionChars,
        },
        view: ui.view,
        left_tab: ui.leftTab,
        right_tab: ui.rightTab,
        console_tab: ui.consoleTab,
        console_visible: ui.consoleVisible,
        running_commands: consoleStore.running.map((r) => ({
          id: r.id,
          pid: r.pid,
          status: r.status,
          label: r.label || r.command,
          command: r.command,
        })),
        problem_count: problems.length,
        problems: problems.slice(0, 30),
        console_tail: consoleStore.tail,
      };
    }

    case "editor.open": {
      const rawPath = String(params.path ?? "").trim();
      if (!rawPath) throw new Error("缺少 path 参数");
      const rel = rawPath.replace(/\\/g, "/");
      const line = typeof params.line === "number" && params.line > 0 ? Math.floor(params.line) : null;
      const col = typeof params.col === "number" && params.col > 0 ? Math.floor(params.col) : undefined;
      await editor.openNote(rel, line ? { line: line - 1 } : null);
      ui.view = "editor";
      if (line) {
        setTimeout(() => {
          window.dispatchEvent(
            new CustomEvent("emd-goto-line", { detail: col ? { line: line - 1, col } : line - 1 }),
          );
        }, 40);
      }
      if (vault.alwaysSelectOpened) {
        void vault.locatePath(rel, { flash: false });
      }
      return { opened: rel, line: line ?? 1, col: col ?? 1 };
    }

    case "editor.reload": {
      const target = typeof params.path === "string" && params.path.trim() ? params.path.trim().replace(/\\/g, "/") : "";
      const targets = target ? [target] : [...editor.tabs];
      const reloaded: string[] = [];
      const skippedDirty: string[] = [];
      for (const p of targets) {
        const doc = editor.docs[p];
        if (!doc || doc.unloaded) continue;
        if (editor.tabDirty(p) && !params.force) {
          skippedDirty.push(p);
          continue;
        }
        const fresh = await api.readTextFile(p);
        editor.reloadDoc(p, fresh, false);
        reloaded.push(p);
      }
      return { reloaded, skipped_dirty: skippedDirty };
    }

    case "editor.save": {
      editor.flushLiveEditor();
      const target = typeof params.path === "string" && params.path.trim() ? params.path.trim().replace(/\\/g, "/") : "";
      const all = !!params.all;
      const saved: string[] = [];
      if (all) {
        for (const p of [...editor.tabs]) {
          if (editor.tabDirty(p)) {
            await editor.save(p);
            saved.push(p);
          }
        }
      } else {
        const p = target || editor.activePath;
        if (p && editor.docs[p]) {
          await editor.save(p);
          saved.push(p);
        }
      }
      return { saved };
    }

    case "ide.notify": {
      const msg = String(params.message ?? "").trim();
      if (!msg) throw new Error("缺少 message 参数");
      const rawLvl = String(params.level ?? "info");
      const level = rawLvl === "success" || rawLvl === "error" ? rawLvl : "info";
      ui.notify(msg, level);
      return { notified: true };
    }

    case "ide.refresh": {
      await vault.refreshTree();
      return { refreshed: true, vcs_branch: vault.vcsBranch };
    }

    case "ide.view": {
      if (typeof params.view === "string") {
        const v = params.view as typeof ui.view;
        if (["editor", "graph", "calendar", "canvas", "jot"].includes(v)) ui.view = v;
      }
      if (typeof params.left_tab === "string") {
        const lt = params.left_tab as typeof ui.leftTab;
        if (["code", "notes", "jots", "tags", "docs", "vcs"].includes(lt)) {
          ui.leftTab = lt;
          ui.leftVisible = true;
        }
      }
      if (typeof params.left_visible === "boolean") ui.leftVisible = params.left_visible;
      if (typeof params.right_tab === "string") {
        ui.setRightTab(params.right_tab as typeof ui.rightTab);
        ui.rightVisible = true;
      }
      if (typeof params.right_visible === "boolean") ui.rightVisible = params.right_visible;
      if (typeof params.console_tab === "string") {
        const ct = params.console_tab as typeof ui.consoleTab;
        if (["output", "terminal", "problems"].includes(ct)) {
          ui.consoleTab = ct;
          ui.consoleVisible = true;
        }
      }
      if (typeof params.console_visible === "boolean") ui.consoleVisible = params.console_visible;
      return {
        view: ui.view,
        left_tab: ui.leftTab,
        left_visible: ui.leftVisible,
        right_tab: ui.rightTab,
        right_visible: ui.rightVisible,
        console_tab: ui.consoleTab,
        console_visible: ui.consoleVisible,
      };
    }

    case "ide.vault.open": {
      const path = String(params.path ?? "").trim();
      if (!path) throw new Error("缺少 path 参数");
      await vault.open(path);
      return { root: vault.root, opened: vault.opened };
    }

    case "ide.console.tail": {
      const maxLines =
        typeof params.lines === "number" && params.lines > 0
          ? Math.min(500, Math.floor(params.lines))
          : 80;
      const runId = typeof params.run_id === "number" ? params.run_id : null;
      const run =
        runId !== null
          ? consoleStore.runs.find((r) => r.id === runId)
          : consoleStore.runs[consoleStore.runs.length - 1];
      if (!run) {
        return { run: null, lines: [] };
      }
      return {
        run: {
          id: run.id,
          pid: run.pid,
          status: run.status,
          code: run.code,
          label: run.label || run.command,
          command: run.command,
        },
        lines: run.lines.slice(-maxLines).map((l) => ({ line: l.line, stderr: l.stderr, lvl: l.lvl })),
      };
    }

    case "ide.console.problems": {
      const out: { run_id: number; loc: string; msg: string; file?: string; line?: number }[] = [];
      for (const run of consoleStore.runs) {
        for (const p of run.problems) {
          out.push({ run_id: run.id, ...p });
          if (out.length >= 200) break;
        }
        if (out.length >= 200) break;
      }
      return { count: out.length, problems: out };
    }

    case "ide.console.clear": {
      consoleStore.clear();
      return { cleared: true };
    }

    case "ide.run_config.execute": {
      const { useRunConfigStore } = await import("../stores/runConfigs");
      const rc = useRunConfigStore();
      if (!rc.loaded) await rc.load();
      const idParam = typeof params.id === "string" ? params.id.trim() : "";
      const nameParam = typeof params.name === "string" ? params.name.trim().toLowerCase() : "";
      const target =
        (idParam && rc.configs.find((c) => c.id === idParam)) ||
        (nameParam && rc.configs.find((c) => c.name.toLowerCase() === nameParam)) ||
        rc.selected;
      if (!target) throw new Error("未找到匹配的运行配置");
      const rawMode = String(params.mode ?? "run");
      const mode: RunMode =
        rawMode === "debug" || rawMode === "jrebel" || rawMode === "jrebel_debug" ? rawMode : "run";
      const res = await rc.execute(target.id, mode);
      if (!res.ok) throw new Error(res.message);
      return { id: target.id, name: target.name, mode, message: res.message };
    }

    case "ide.recipe.run": {
      const action = String(params.action ?? "").trim();
      if (!action) throw new Error("缺少 action 参数");
      const variant = typeof params.variant === "string" ? params.variant.trim() : "";
      const resp = await api.recipeRun(action, variant);
      if (resp.ok && resp.cmd_id) {
        consoleStore.trackSpawned(resp.cmd_id, resp.command || action, {
          action,
          label: `配方 · ${action}${variant ? ` (${variant})` : ""}`,
        });
      }
      return resp;
    }

    case "ide.hot_reload": {
      const rawScope = String(params.scope ?? "auto");
      const scope =
        rawScope === "backend" || rawScope === "frontend" || rawScope === "all" ? rawScope : "auto";
      const { quickHotBuild } = await import("./quickBuild");
      const ok = await quickHotBuild(scope);
      return { ok, scope };
    }

    case "ide.ai.ask": {
      const prompt = String(params.prompt ?? "").trim();
      if (!prompt) throw new Error("缺少 prompt 参数");
      const agent = useAgentStore();
      if (params.open_panel !== false) agent.openPanel();
      if (agent.streaming) throw new Error("AI 面板当前正在执行对话，请稍后再试");
      const files = Array.isArray(params.files)
        ? params.files.filter((x): x is string => typeof x === "string" && x.trim().length > 0)
        : [];
      if (files.length) {
        agent.attachFiles(
          files.map((p) => ({
            path: p.replace(/\\/g, "/"),
            name: p.replace(/\\/g, "/").split("/").pop() || p,
            isDir: false,
            kind: p.toLowerCase().endsWith(".md") ? ("note" as const) : ("code" as const),
          })),
        );
      }
      // 异步启动，不阻塞 RPC 返回
      void agent.run(prompt);
      return { started: true, attached_files: files.length };
    }

    default:
      throw new Error(`前端不支持的自动化方法：${method}`);
  }
}

export async function initCliBridge(): Promise<void> {
  if (initialized) return;
  initialized = true;
  try {
    unlisten = await listen<BridgeReq>("cli-bridge-req", async (ev) => {
      const { req_id, method, params } = ev.payload;
      try {
        const result = await handleBridgeReq(method, params || {});
        await invoke("cli_bridge_reply", { reqId: req_id, ok: true, result, error: null });
      } catch (e) {
        await invoke("cli_bridge_reply", {
          reqId: req_id,
          ok: false,
          result: null,
          error: e instanceof Error ? e.message : String(e),
        });
      }
    });
  } catch {
    initialized = false;
  }
}

export function disposeCliBridge(): void {
  unlisten?.();
  unlisten = null;
  initialized = false;
}
