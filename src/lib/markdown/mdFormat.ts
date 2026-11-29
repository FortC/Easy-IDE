/**
 * Markdown 源码格式工具动作（按需懒加载，不占首屏 JS 预算）。
 * 仅在点击 Markdown 工具栏按钮或按下 Ctrl+B / Ctrl+I 时动态加载。
 */
import type { EditorView } from "@codemirror/view";
import { t } from "../../i18n";

export function runMdFormatAction(v: EditorView, key: string) {
  const map: Record<string, () => void> = {
    h1: () => toggleHeading(v, 1),
    h2: () => toggleHeading(v, 2),
    h3: () => toggleHeading(v, 3),
    bold: () => wrapSel(v, "**"),
    italic: () => wrapSel(v, "*"),
    strike: () => wrapSel(v, "~~"),
    icode: () => wrapSel(v, "`"),
    mark: () => wrapSel(v, "==", "==", t("se.phMark")),
    link: () => insertLink(v, false),
    wikilink: () => wrapSel(v, "[[", "]]", t("se.phNote")),
    image: () => insertLink(v, true),
    ul: () => toggleLinePrefix(v, "- "),
    ol: () => toggleLinePrefix(v, "1. "),
    task: () => toggleLinePrefix(v, "- [ ] "),
    quote: () => toggleLinePrefix(v, "> "),
    table: () => insertBlock(v, t("se.table")),
    hr: () => insertBlock(v, "---"),
    taskdone: () => toggleTaskDone(v),
    indent: () => indentLines(v, 1),
    outdent: () => indentLines(v, -1),
    clearfmt: () => clearFormat(v),
  };
  map[key]?.();
  v.focus();
}

/** 任务行勾选切换：- [ ] ↔ - [x] */
export function toggleTaskDone(v: EditorView) {
  const { state } = v;
  const sel = state.selection.main;
  const first = state.doc.lineAt(sel.from).number;
  const last = state.doc.lineAt(sel.to).number;
  const changes: { from: number; to?: number; insert: string }[] = [];
  const re = /^(\s*(?:[-*+]|\d+\.)\s+\[)( |x|X)(\])/;
  for (let n = first; n <= last; n++) {
    const line = state.doc.line(n);
    const m = re.exec(line.text);
    if (m) {
      const from = line.from + m[1].length;
      changes.push({ from, to: from + 1, insert: m[2] === " " ? "x" : " " });
    }
  }
  if (changes.length === 0) {
    changes.push({ from: state.doc.line(first).from, insert: "- [x] " });
  }
  v.dispatch({ changes });
}

/** 缩进 / 减少 缩进（2 空格） */
export function indentLines(v: EditorView, dir: 1 | -1) {
  const { state } = v;
  const sel = state.selection.main;
  const first = state.doc.lineAt(sel.from).number;
  const last = state.doc.lineAt(sel.to).number;
  const changes: { from: number; to?: number; insert: string }[] = [];
  for (let n = first; n <= last; n++) {
    const line = state.doc.line(n);
    if (dir === 1) {
      changes.push({ from: line.from, insert: "  " });
    } else if (line.text.startsWith("  ")) {
      changes.push({ from: line.from, to: line.from + 2, insert: "" });
    } else if (line.text.startsWith(" ") || line.text.startsWith("\t")) {
      changes.push({ from: line.from, to: line.from + 1, insert: "" });
    }
  }
  v.dispatch({ changes });
}

/** 清除选区内常见 markdown 标记 */
export function clearFormat(v: EditorView) {
  const { state } = v;
  const sel = state.selection.main;
  let text = state.sliceDoc(sel.from, sel.to);
  text = text
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/\*([^*]+)\*/g, "$1")
    .replace(/~~([^~]+)~~/g, "$1")
    .replace(/==([^=]+)==/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/^#{1,6}\s+/gm, "")
    .replace(/^>\s?/gm, "")
    .replace(/^\s*[-*+]\s+(\[[ xX]\]\s+)?/gm, "")
    .replace(/^\s*\d+\.\s+/gm, "");
  v.dispatch({
    changes: { from: sel.from, to: sel.to, insert: text },
    selection: { anchor: sel.from + text.length },
  });
}

/** 选区包裹/解包（再次点击取消） */
export function wrapSel(v: EditorView, before: string, after = before, placeholder = t("se.phText")) {
  const { state } = v;
  const sel = state.selection.main;
  const selected = state.sliceDoc(sel.from, sel.to);
  const hasEmpty = selected.length === 0;
  const text = hasEmpty ? placeholder : selected;

  const beforeCtx = state.sliceDoc(Math.max(0, sel.from - before.length), sel.from);
  const afterCtx = state.sliceDoc(sel.to, Math.min(state.doc.length, sel.to + after.length));
  if (beforeCtx === before && afterCtx === after && !hasEmpty) {
    v.dispatch({
      changes: [
        { from: sel.from - before.length, to: sel.from, insert: "" },
        { from: sel.to, to: sel.to + after.length, insert: "" },
      ],
      selection: { anchor: sel.from - before.length },
    });
    return;
  }
  v.dispatch({
    changes: { from: sel.from, to: sel.to, insert: before + text + after },
    selection: {
      anchor: sel.from + before.length,
      head: sel.from + before.length + text.length,
    },
  });
}

/** 链接/图片：插入后选中占位文字，直接输入替换 */
export function insertLink(v: EditorView, isImage: boolean) {
  const { state } = v;
  const sel = state.selection.main;
  const selected = state.sliceDoc(sel.from, sel.to);
  const alt = selected || (isImage ? t("se.phAlt") : t("se.phLink"));
  const url = isImage ? t("se.phImg") : "https://";
  const insert = `${isImage ? "!" : ""}[${alt}](${url})`;
  v.dispatch({
    changes: { from: sel.from, to: sel.to, insert },
    selection: { anchor: sel.from + (isImage ? 2 : 1), head: sel.from + (isImage ? 2 : 1) + alt.length },
  });
}

/** 行前缀切换：全部已带则去掉，否则加上 */
export function toggleLinePrefix(v: EditorView, prefix: string) {
  const { state } = v;
  const sel = state.selection.main;
  const first = state.doc.lineAt(sel.from).number;
  const last = state.doc.lineAt(sel.to).number;
  const changes: { from: number; to?: number; insert: string }[] = [];
  let allHave = true;
  for (let n = first; n <= last; n++) {
    if (!state.doc.line(n).text.startsWith(prefix)) allHave = false;
  }
  for (let n = first; n <= last; n++) {
    const line = state.doc.line(n);
    if (allHave) {
      changes.push({ from: line.from, to: line.from + prefix.length, insert: "" });
    } else if (!line.text.startsWith(prefix)) {
      changes.push({ from: line.from, insert: prefix });
    }
  }
  v.dispatch({ changes });
}

/** 标题切换：其它级别替换为该级别，相同则取消 */
export function toggleHeading(v: EditorView, level: number) {
  const prefix = "#".repeat(level) + " ";
  const { state } = v;
  const sel = state.selection.main;
  const first = state.doc.lineAt(sel.from).number;
  const last = state.doc.lineAt(sel.to).number;
  const changes: { from: number; to?: number; insert: string }[] = [];
  const re = /^#{1,6} /;
  for (let n = first; n <= last; n++) {
    const line = state.doc.line(n);
    const m = re.exec(line.text);
    if (m && m[0] === prefix) {
      changes.push({ from: line.from, to: line.from + prefix.length, insert: "" });
    } else if (m) {
      changes.push({ from: line.from, to: line.from + m[0].length, insert: prefix });
    } else {
      changes.push({ from: line.from, insert: prefix });
    }
  }
  v.dispatch({ changes });
}

/** 块级插入（表格/分隔线）：保证前后空行 */
export function insertBlock(v: EditorView, text: string) {
  const { state } = v;
  const sel = state.selection.main;
  const atLineStart = state.doc.lineAt(sel.from).from === sel.from;
  const prefix = atLineStart ? "" : "\n\n";
  v.dispatch({
    changes: { from: sel.from, to: sel.to, insert: prefix + text + "\n" },
    selection: { anchor: sel.from + prefix.length + text.length + 1 },
  });
}
