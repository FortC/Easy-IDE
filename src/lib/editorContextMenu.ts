/**
 * 仿 IntelliJ IDEA 代码编辑器右键菜单（按需懒加载，零首屏占用）
 * 涵盖：跳定义 / 查引用 / 文件结构 / 书签 / 本行提交 / 复制引用 / AI 解读 / 整理缩进 / 剪贴板。
 */
import type { EditorView } from "@codemirror/view";
import type { DropItem } from "../components/common/DropdownMenu.vue";
import { useEditorStore } from "../stores/editor";
import { useVaultStore } from "../stores/vault";
import { useUiStore } from "../stores/ui";
import { useAgentStore } from "../stores/agent";

export interface EditorContextInfo {
  path: string;
  lineNo: number;
  word: string;
  hasSelection: boolean;
  hasVcs: boolean;
  isBookmarked: boolean;
}

export function buildEditorContextItems(info: EditorContextInfo): DropItem[] {
  const items: DropItem[] = [];
  if (info.word) {
    items.push(
      { key: "gotoDef", label: `跳转到定义「${info.word}」`, icon: "external-link", hint: "Ctrl+B" },
      { key: "findUsages", label: `查找「${info.word}」的全部引用`, icon: "search", hint: "Alt+F7" },
    );
  } else {
    items.push({ key: "findUsages", label: "查找符号引用", icon: "search", hint: "Alt+F7" });
  }
  items.push(
    { key: "fileStructure", label: "文件结构速跳", icon: "list", hint: "Ctrl+F12" },
    { key: "sep-nav", label: "", separator: true },
    {
      key: "toggleBookmark",
      label: info.isBookmarked ? "取消本行书签" : "添加行书签",
      icon: "bookmark",
      hint: "F11",
    },
  );
  if (info.hasVcs) {
    items.push({ key: "blameLine", label: "查看本行提交记录", icon: "git-branch" });
  }
  items.push(
    { key: "copyRef", label: "复制引用（类名#方法 / 路径:行号）", icon: "link", hint: "Ctrl+Alt+Shift+C" },
    { key: "sep-ai", label: "", separator: true },
  );
  if (info.hasSelection) {
    items.push(
      { key: "aiExplain", label: "AI 解读选中代码", icon: "zap", hint: "Ctrl+I" },
      { key: "aiRefactor", label: "AI 重构优化选中代码", icon: "sliders" },
      { key: "aiComment", label: "AI 生成中文注释", icon: "pencil" },
      { key: "aiTest", label: "AI 生成单元测试", icon: "check-square" },
    );
  } else {
    items.push({ key: "aiAsk", label: "在 AI 面板中提问", icon: "zap", hint: "Ctrl+I" });
  }
  items.push(
    { key: "formatIndent", label: "整理缩进", icon: "sliders", hint: "Ctrl+Alt+L" },
    { key: "sep-clip", label: "", separator: true },
    { key: "cut", label: "剪切", icon: "eraser", hint: "Ctrl+X", disabled: !info.hasSelection },
    { key: "copy", label: "复制", icon: "copy", hint: "Ctrl+C", disabled: !info.hasSelection },
    { key: "paste", label: "粘贴", icon: "file-plus", hint: "Ctrl+V" },
    { key: "selectAll", label: "全选", icon: "check-square", hint: "Ctrl+A" },
  );
  return items;
}

/** 提取光标所在的最内层类名与方法名，用于 IDEA 风格「复制引用」(`Class#method` 或 `path:line`) */
export function buildCopyReference(docText: string, path: string, lineNo: number): string {
  const lines = docText.split(/\r?\n/);
  const maxIdx = Math.min(lines.length, Math.max(1, lineNo)) - 1;
  let cls = "";
  let method = "";
  for (let i = maxIdx; i >= 0; i--) {
    const t = lines[i].trim();
    if (!method) {
      const mJava =
        /^(?:@[\w.]+(?:\([^)]*\))?\s+)*(?:(?:public|private|protected|static|final|synchronized|abstract|default|async)\s+)*(?:<[^>=]+>\s*)?[\w$.\[\]<>,? ]+?\s+([A-Za-z_$][\w$]*)\s*\([^)]*\)\s*(?:throws\s+[\w$., ]+)?\{/.exec(
          t,
        );
      const mFn =
        /^(?:export\s+)?(?:default\s+)?(?:async\s+)?(?:function|def|fn|fun)\s+([A-Za-z_$][\w$]*)\s*\(/.exec(t);
      const cand = mFn?.[1] ?? mJava?.[1];
      if (cand && !["if", "for", "while", "switch", "catch", "try", "else"].includes(cand)) {
        method = cand;
      }
    }
    const mCls =
      /^(?:export\s+)?(?:default\s+)?(?:(?:public|private|protected|static|final|abstract|sealed|data|open)\s+)*(?:class|@?interface|enum|record|struct|trait|object)\s+([A-Za-z_$][\w$]*)/.exec(
        t,
      );
    if (mCls) {
      cls = mCls[1];
      break;
    }
  }
  const cleanPath = path.replace(/\\/g, "/");
  if (cls && method) return `${cls}#${method} (${cleanPath}:${lineNo})`;
  if (cls) return `${cls} (${cleanPath}:${lineNo})`;
  return `${cleanPath}:${lineNo}`;
}

export async function copyCurrentReference(view?: EditorView | null): Promise<void> {
  const editor = useEditorStore();
  const ui = useUiStore();
  if (!editor.activePath) return;
  const lineNo = view
    ? view.state.doc.lineAt(view.state.selection.main.head).number
    : editor.cursorLine;
  const docText = view ? view.state.doc.toString() : editor.content;
  const refStr = buildCopyReference(docText, editor.activePath, lineNo);
  try {
    await navigator.clipboard.writeText(refStr);
    ui.notify(`已复制引用：${refStr}`, "success");
  } catch {
    ui.notify("复制到剪贴板失败", "error");
  }
}

export async function toggleCurrentLineBookmark(view?: EditorView | null): Promise<void> {
  const editor = useEditorStore();
  const ui = useUiStore();
  if (!editor.activePath) return;
  const lineNo = view
    ? view.state.doc.lineAt(view.state.selection.main.head).number
    : editor.cursorLine;
  const preview = view
    ? view.state.doc.line(Math.min(lineNo, view.state.doc.lines)).text
    : (editor.content.split(/\r?\n/)[lineNo - 1] ?? "");
  const bm = await import("./bookmarks");
  const added = bm.toggleBookmark(editor.activePath, lineNo, preview);
  if (view) bm.syncEditorBookmarks(view, editor.activePath);
  const name = editor.activePath.split("/").pop() ?? editor.activePath;
  ui.notify(
    added ? `已添加书签：${name}:${lineNo}` : `已取消书签：${name}:${lineNo}`,
    "info",
  );
}

export async function execEditorContextAction(
  key: string,
  view: EditorView,
  info: EditorContextInfo,
  callbacks: {
    gotoDef: () => void;
    findUsages: () => void;
    reformat: () => void;
  },
): Promise<void> {
  const ui = useUiStore();
  const agent = useAgentStore();
  const vault = useVaultStore();

  if (key === "gotoDef") {
    callbacks.gotoDef();
    return;
  }
  if (key === "findUsages") {
    callbacks.findUsages();
    return;
  }
  if (key === "fileStructure") {
    ui.structureOpen = true;
    return;
  }
  if (key === "toggleBookmark") {
    await toggleCurrentLineBookmark(view);
    return;
  }
  if (key === "blameLine") {
    if (vault.vcsKind === "none") return;
    const { inspectLineCommit } = await import("./editorVcs");
    await inspectLineCommit(info.path, info.lineNo);
    return;
  }
  if (key === "copyRef") {
    await copyCurrentReference(view);
    return;
  }
  if (key === "aiExplain") {
    agent.openPanel();
    void agent.run("请简明解读选中的这段代码逻辑、关键依赖与潜在风险。");
    return;
  }
  if (key === "aiRefactor") {
    agent.openPanel();
    void agent.run("请审查选中的这段代码，指出可读性、边界或性能隐患，并给出可直接应用的重构建议。");
    return;
  }
  if (key === "aiComment") {
    agent.openPanel();
    void agent.run("请为选中的这段代码补充清晰、简洁的中文文档注释与关键逻辑注释，不改变原有业务逻辑。");
    return;
  }
  if (key === "aiTest") {
    agent.openPanel();
    void agent.run("请为选中的这段代码编写覆盖正常路径与关键边界条件的单元测试用例。");
    return;
  }
  if (key === "aiAsk") {
    agent.openPanel();
    setTimeout(() => window.dispatchEvent(new CustomEvent("emd-focus-ai-input")), 60);
    return;
  }
  if (key === "formatIndent") {
    callbacks.reformat();
    ui.notify("已整理代码缩进", "info");
    return;
  }
  const sel = view.state.selection.main;
  if (key === "copy" && !sel.empty) {
    await navigator.clipboard.writeText(view.state.sliceDoc(sel.from, sel.to));
    return;
  }
  if (key === "cut" && !sel.empty) {
    await navigator.clipboard.writeText(view.state.sliceDoc(sel.from, sel.to));
    view.dispatch({ changes: { from: sel.from, to: sel.to, insert: "" } });
    return;
  }
  if (key === "paste") {
    try {
      const txt = await navigator.clipboard.readText();
      if (txt) {
        view.dispatch({
          changes: { from: sel.from, to: sel.to, insert: txt },
          selection: { anchor: sel.from + txt.length },
          scrollIntoView: true,
        });
      }
    } catch {
      ui.notify("请使用 Ctrl+V 粘贴", "info");
    }
    return;
  }
  if (key === "selectAll") {
    view.dispatch({ selection: { anchor: 0, head: view.state.doc.length } });
    view.focus();
  }
}
