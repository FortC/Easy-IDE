import { api } from "../ipc/tauri";
import type { DropItem } from "../components/common/DropdownMenu.vue";
import { useAgentStore } from "../stores/agent";
import { useEditorStore } from "../stores/editor";
import { useNotesIndexStore } from "../stores/notesIndex";
import { useSettingsStore } from "../stores/settings";
import { useUiStore } from "../stores/ui";
import { useVaultStore } from "../stores/vault";
import { t } from "../i18n";

let autoUpdateScheduled = false;

function scheduleAutoUpdateCheck() {
  if (autoUpdateScheduled) return;
  autoUpdateScheduled = true;
  // 冷启动 4.5 秒后再静默检查，确保完全不抢占首屏与工作区索引资源
  setTimeout(() => {
    void import("./updater").then((m) => m.checkUpdatesSilently());
  }, 4500);
}

/** 应用启用的 CSS 片段（配置目录 snippets/*.css → 注入 <style>） */
export async function applyCssSnippets(): Promise<void> {
  scheduleAutoUpdateCheck();
  const settings = useSettingsStore();
  document.querySelectorAll("style[data-emd-snippet]").forEach((n) => n.remove());
  try {
    const files = await api.snippetFiles();
    for (const f of files) {
      if (!settings.data.css_snippets.find((s) => s.name === f)) {
        settings.data.css_snippets.push({ name: f, enabled: false });
      }
    }
    settings.data.css_snippets = settings.data.css_snippets.filter((s) =>
      files.includes(s.name),
    );
    for (const s of settings.data.css_snippets) {
      if (!s.enabled) continue;
      const css = await api.readSnippetFile(s.name);
      const style = document.createElement("style");
      style.setAttribute("data-emd-snippet", s.name);
      style.textContent = css;
      document.head.appendChild(style);
    }
    await settings.persist();
  } catch {
    /* 片段目录不可用时静默 */
  }
}

async function fallbackOpen(): Promise<void> {
  const settings = useSettingsStore();
  const vault = useVaultStore();
  const last = settings.data.last_vault;
  if (last && !vault.opened) {
    try {
      await vault.open(last);
    } catch {
      /* 保持欢迎页 */
    }
  }
}

/** 系统打开文件（右键/双击）模式选择确认后的执行流程 */
export async function execOsOpenChoice(
  abs: string,
  mode: "vault" | "temp" | "cancel",
): Promise<void> {
  const vault = useVaultStore();
  const editor = useEditorStore();
  const ui = useUiStore();
  if (mode === "cancel") {
    await fallbackOpen();
    return;
  }
  try {
    const res =
      mode === "vault"
        ? await api.openPathFromOs(abs)
        : await api.openAsTemp(abs);
    await vault.applyOpened(res.root, res.notes);
    if (res.rel.toLowerCase().endsWith(".canvas")) {
      ui.canvasPath = res.rel;
      ui.view = "canvas";
    } else {
      await editor.openNote(res.rel, null, res.origin_abs);
      ui.view = "editor";
    }
  } catch (e) {
    ui.notify(`打开文件失败：${String(e)}`, "error");
    await fallbackOpen();
  }
}

/** 全局快捷键动作分发（懒加载，仅按键时触发，不占首屏包） */
export function dispatchGlobalShortcut(action: string): void {
  const ui = useUiStore();
  const editor = useEditorStore();
  const vault = useVaultStore();
  switch (action) {
    case "fileSearch":
      ui.openSearch("file");
      break;
    case "classSearch":
      ui.openSearch("class");
      break;
    case "symbolSearch":
      ui.openSearch("symbol");
      break;
    case "contentSearch":
      ui.openSearch("content");
      break;
    case "gotoLine":
      if (editor.isOpen && ui.view === "editor") {
        window.dispatchEvent(new CustomEvent("emd-open-goto-line"));
      }
      break;
    case "locateFile":
      if (editor.activePath) void vault.locatePath(editor.activePath, { openPanel: true, flash: true });
      break;
    case "fileStructure":
      if (editor.isOpen && ui.view === "editor") {
        ui.structureOpen = !ui.structureOpen;
      } else {
        ui.rightVisible = true;
        ui.setRightTab("outline");
      }
      break;
    case "toggleProject":
      if (ui.leftVisible && ui.leftTab === "code") ui.leftVisible = false;
      else {
        ui.leftTab = "code";
        ui.leftVisible = true;
      }
      break;
    case "toggleVcs":
      if (ui.leftVisible && ui.leftTab === "vcs") ui.leftVisible = false;
      else {
        ui.leftTab = "vcs";
        ui.leftVisible = true;
      }
      break;
    case "toggleTerminal":
      if (ui.consoleVisible && ui.consoleTab === "terminal") ui.consoleVisible = false;
      else {
        ui.consoleTab = "terminal";
        ui.consoleVisible = true;
      }
      break;
    case "runCurrent":
    case "debugCurrent":
      void import("./actions").then((m) =>
        m.runOrDebugCurrent(action === "debugCurrent" ? "debug" : "run"),
      );
      break;
    case "buildProject":
      void import("./actions").then((m) => m.buildCurrentProject());
      break;
    case "newNote":
      ui.openNewNote();
      break;
    case "daily":
      void import("./actions").then((m) => m.openDailyNote());
      break;
    case "cycleMode":
      if (ui.context === "dev") ui.recentOpen = !ui.recentOpen;
      else editor.cycleMode();
      break;
    case "graph":
      if (editor.isDirty) void editor.save();
      ui.view = ui.view === "graph" ? "editor" : "graph";
      break;
    case "settings":
      ui.settingsOpen = true;
      break;
    case "save":
      void editor.save();
      break;
    case "nextTab":
      editor.cycleTab(1);
      break;
    case "prevTab":
      editor.cycleTab(-1);
      break;
    case "closeTab":
      if (editor.activePath) void editor.closeTab(editor.activePath);
      break;
    case "reopenTab":
      void editor.reopenClosedTab().then((p) => {
        if (p) ui.notify(`已恢复标签：${p.split("/").pop()}`, "info");
        else ui.notify("没有可恢复的已关闭标签", "info");
      });
      break;
    case "lastEdit":
      if (editor.lastEditLoc) {
        const loc = editor.lastEditLoc;
        if (editor.activePath) {
          void import("./gotoDef").then((m) =>
            m.recordNavLocation(editor.activePath, editor.cursorLine),
          );
        }
        if (loc.path === editor.activePath) {
          window.dispatchEvent(new CustomEvent("emd-goto-line", { detail: Math.max(0, loc.line - 1) }));
        } else {
          void editor.openNote(loc.path, { line: Math.max(0, loc.line - 1) });
          ui.view = "editor";
        }
      } else {
        ui.notify("暂无最近编辑位置记录", "info");
      }
      break;
    case "navBack":
      window.dispatchEvent(new CustomEvent("emd-nav-go", { detail: "back" }));
      break;
    case "navForward":
      window.dispatchEvent(new CustomEvent("emd-nav-go", { detail: "fwd" }));
      break;
    case "toggleBookmark":
      if (editor.isOpen) {
        void import("./editorContextMenu").then((m) => m.toggleCurrentLineBookmark());
      }
      break;
    case "bookmarks":
      ui.bookmarksOpen = !ui.bookmarksOpen;
      break;
    case "copyRef":
      if (editor.isOpen) {
        void import("./editorContextMenu").then((m) => m.copyCurrentReference());
      }
      break;
  }
}

/** 编辑器右上角「更多」菜单执行器（懒加载） */
export async function execEditorMenuAction(key: string): Promise<void> {
  const editor = useEditorStore();
  const vault = useVaultStore();
  const ui = useUiStore();
  const agentStore = useAgentStore();
  if (key === "selectInTree" && editor.activePath) {
    await vault.locatePath(editor.activePath, { openPanel: true, flash: true });
    return;
  }
  if (key === "reveal" && editor.activePath) {
    try {
      await api.revealInExplorer(editor.activePath);
    } catch (e) {
      ui.notify(String(e), "error");
    }
    return;
  }
  if (key === "copyRel" && editor.activePath) {
    await vault.copyPathToClipboard(editor.activePath, false);
    ui.notify(t("fe.copied"), "success");
    return;
  }
  if (key === "copyAbs" && editor.activePath) {
    await vault.copyPathToClipboard(editor.activePath, true);
    ui.notify(t("fe.copied"), "success");
    return;
  }
  if (key === "aisum") {
    if (!editor.isOpen) return;
    agentStore.openPanel();
    void agentStore.run(
      "请为当前打开的文件做要点总结（不超过 8 条），指出关键设计与潜在问题。",
    );
    return;
  }
  if (key === "aiask") {
    agentStore.openPanel();
    return;
  }
  if (["md", "html", "pdf"].includes(key)) {
    if (editor.isDirty) await editor.save();
    try {
      const { exportHtml, exportMarkdown, exportPdf } = await import("./export");
      if (key === "md") await exportMarkdown();
      else if (key === "html") await exportHtml();
      else await exportPdf();
    } catch (e) {
      ui.notify(`${t("ed.exportFail")}: ${e}`, "error");
    }
    return;
  }
  if (key === "graph") {
    if (editor.isDirty) void editor.save();
    ui.view = "graph";
  } else if (key === "search") {
    ui.openSearch("content");
  }
}

export function buildEditorMenuItems(isOpen: boolean, isMd: boolean): DropItem[] {
  const items: DropItem[] = [
    { key: "aisum", label: t("ed.aiSum"), icon: "play" },
    { key: "aiask", label: t("ed.aiAsk"), icon: "play" },
  ];
  if (isOpen) {
    items.push(
      { key: "sep-loc", label: "", separator: true },
      { key: "selectInTree", label: t("tab.selectInTree"), icon: "crosshair", hint: "Alt+F1" },
      { key: "reveal", label: t("fe.reveal"), icon: "folder-open" },
      { key: "copyRel", label: t("fe.copyRel"), icon: "copy" },
      { key: "copyAbs", label: t("fe.copyAbs"), icon: "link" },
    );
  }
  if (isMd) {
    items.push(
      { key: "sep-ai", label: "", separator: true },
      { key: "md", label: t("ed.expMd"), icon: "download", hint: t("ed.keepWiki") },
      { key: "html", label: t("ed.expHtml"), icon: "download", hint: t("ed.singleFile") },
      { key: "pdf", label: t("ed.expPdf"), icon: "download", hint: t("ed.printHint") },
      { key: "sep-view", label: "", separator: true },
      { key: "graph", label: t("ed.openGraph"), icon: "share-2", hint: "Ctrl+G" },
    );
  }
  items.push({ key: "search", label: t("ed.searchAll"), icon: "search", hint: "Ctrl+Shift+F" });
  return items;
}

export async function editorApplyTemplate(path: string, title: string): Promise<void> {
  const editor = useEditorStore();
  const ui = useUiStore();
  if (!editor.isOpen) return;
  try {
    const [{ applyTemplateVars }, raw] = await Promise.all([
      import("./template"),
      api.readTextFile(path),
    ]);
    const text = applyTemplateVars(raw, title);
    window.dispatchEvent(new CustomEvent("emd-insert-text", { detail: text }));
    ui.notify("已插入模板内容", "success");
  } catch (e) {
    ui.notify(`${t("ed.readTplFail")}: ${e}`, "error");
  }
}

export async function editorRenameCurrent(name: string): Promise<void> {
  const editor = useEditorStore();
  const vault = useVaultStore();
  const indexStore = useNotesIndexStore();
  const ui = useUiStore();
  try {
    const newPath = await api.renamePath(editor.activePath, name);
    editor.renameSelf(newPath);
    await vault.refreshParents(newPath);
    await indexStore.rebuild();
    ui.notify(`已重命名为「${name}」`, "success");
  } catch (e) {
    ui.notify(`${t("ed.renameFail")}: ${e}`, "error");
  }
}

export async function editorCreateFileAtRoot(name: string): Promise<void> {
  const editor = useEditorStore();
  const vault = useVaultStore();
  const ui = useUiStore();
  const clean = name.trim().replace(/^\/+|\/+$/g, "");
  if (!clean) return;
  try {
    if (await api.pathExists(clean)) {
      ui.notify(`${t("fe.exists")}: ${clean}`, "error");
      return;
    }
    await api.writeTextFile(clean, "");
    await vault.refreshParents(clean);
    await editor.openNote(clean);
    ui.view = "editor";
    ui.notify(`已新建文件「${clean}」`, "success");
  } catch (e) {
    ui.notify(String(e), "error");
  }
}
