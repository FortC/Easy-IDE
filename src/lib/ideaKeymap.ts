/**
 * IntelliJ IDEA 常用代码编辑器快捷键扩展（按需懒加载，零首屏 JS 占用）。
 *
 * 涵盖高频肌肉记忆：
 * - Ctrl+F / Ctrl+R / F3 / Shift+F3：文件内查找与替换
 * - Ctrl+D：复制当前行或选区（Duplicate Line/Selection）
 * - Ctrl+Y：删除当前行（Delete Line）
 * - Shift+Enter / Ctrl+Alt+Enter：下方 / 上方另起新行并保持缩进
 * - Alt+Shift+↑ / ↓：上移 / 下移当前行
 * - Ctrl+Shift+/：切换块注释
 * - Ctrl+B / F4：跳转到定义（代码文件）
 * - Alt+F7：查找符号引用（代码文件）
 * - Ctrl+Alt+L：整理缩进（Reformat Indent）
 * - Ctrl+Shift+U：大小写切换（Toggle Case）
 * - Ctrl+Shift+J：智能合并行（Join Lines）
 * - Ctrl+- / Ctrl+= / Ctrl+Shift+- / Ctrl+Shift+=：代码折叠/展开
 */
import type { Extension } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { deleteLine, indentSelection, moveLineDown, moveLineUp } from "@codemirror/commands";
import { completionStatus } from "@codemirror/autocomplete";
import { foldAll, foldCode, indentUnit, unfoldAll, unfoldCode } from "@codemirror/language";
import {
  findNext,
  findPrevious,
  highlightSelectionMatches,
  openSearchPanel,
  search,
  selectNextOccurrence,
} from "@codemirror/search";

export interface IdeaKeymapOpts {
  isMd: boolean;
  getPath: () => string;
  onGotoDef?: (v: EditorView) => boolean;
  onFindUsages?: (v: EditorView) => boolean;
  onNavBack?: () => boolean;
  onNavForward?: () => boolean;
}

/** IDEA Ctrl+D：无选区复制整行到下一行；有选区则紧接选区末尾复制一份 */
function duplicateLineOrSelection(v: EditorView): boolean {
  const { state } = v;
  const sel = state.selection.main;
  if (!sel.empty) {
    const text = state.sliceDoc(sel.from, sel.to);
    v.dispatch({
      changes: { from: sel.to, insert: text },
      selection: { anchor: sel.to, head: sel.to + text.length },
      scrollIntoView: true,
    });
    return true;
  }
  const line = state.doc.lineAt(sel.head);
  const col = sel.head - line.from;
  const insert = "\n" + line.text;
  v.dispatch({
    changes: { from: line.to, insert },
    selection: { anchor: line.to + 1 + col },
    scrollIntoView: true,
  });
  return true;
}

/** IDEA Shift+Enter：无论光标在行中何处，直接在下方另起一行并继承当前缩进 */
function startNewLineBelow(v: EditorView): boolean {
  const { state } = v;
  const line = state.doc.lineAt(state.selection.main.head);
  const indent = /^[\t ]*/.exec(line.text)?.[0] ?? "";
  const extra = /[{(\[]\s*$/.test(line.text) ? state.facet(indentUnit) || "  " : "";
  const insert = "\n" + indent + extra;
  v.dispatch({
    changes: { from: line.to, insert },
    selection: { anchor: line.to + insert.length },
    scrollIntoView: true,
  });
  return true;
}

/** 日常编码习惯：光标位于 `{|}` / `(|)` / `[|]` 中间按 Enter 自动展开成三行并缩进 */
function smartBracketEnter(v: EditorView): boolean {
  if (completionStatus(v.state) === "active") return false;
  const { state } = v;
  const sel = state.selection.main;
  if (!sel.empty) return false;
  const before = state.sliceDoc(Math.max(0, sel.head - 1), sel.head);
  const after = state.sliceDoc(sel.head, Math.min(state.doc.length, sel.head + 1));
  const isPair =
    (before === "{" && after === "}") ||
    (before === "(" && after === ")") ||
    (before === "[" && after === "]");
  if (!isPair) return false;
  const line = state.doc.lineAt(sel.head);
  const baseIndent = /^[\t ]*/.exec(line.text)?.[0] ?? "";
  const unit = state.facet(indentUnit) || "  ";
  const inner = `\n${baseIndent}${unit}`;
  const tail = `\n${baseIndent}`;
  v.dispatch({
    changes: { from: sel.head, to: sel.head, insert: inner + tail },
    selection: { anchor: sel.head + inner.length },
    scrollIntoView: true,
    userEvent: "input.enter",
  });
  return true;
}

/** 日常编码习惯：行首全为空格时 Backspace 一次退格一个缩进制表位，免去连按 4 下 */
function smartIndentBackspace(v: EditorView): boolean {
  const { state } = v;
  const sel = state.selection.main;
  if (!sel.empty) return false;
  const unit = state.facet(indentUnit) || "  ";
  if (unit === "\t" || unit.length < 2) return false;
  const line = state.doc.lineAt(sel.head);
  const col = sel.head - line.from;
  if (col < 2) return false;
  const before = line.text.slice(0, col);
  if (!/^ +$/.test(before)) return false;
  const step = ((col - 1) % unit.length) + 1;
  if (step <= 1) return false;
  v.dispatch({
    changes: { from: sel.head - step, to: sel.head, insert: "" },
    selection: { anchor: sel.head - step },
    scrollIntoView: true,
    userEvent: "delete.backward",
  });
  return true;
}

/** 日常编码习惯：Smart Home（首次按跳至首个非空字符，再按跳至第 0 列） */
function smartHome(v: EditorView, extend: boolean): boolean {
  const { state } = v;
  const sel = state.selection.main;
  const line = state.doc.lineAt(sel.head);
  const firstNonWs = line.from + (line.text.length - line.text.trimStart().length);
  const target =
    firstNonWs < line.to && sel.head !== firstNonWs ? firstNonWs : line.from;
  v.dispatch({
    selection: extend ? { anchor: sel.anchor, head: target } : { anchor: target },
    scrollIntoView: true,
  });
  return true;
}

/** IDEA Ctrl+Alt+Enter：在当前行上方插入空行并继承缩进 */
function startNewLineAbove(v: EditorView): boolean {
  const { state } = v;
  const line = state.doc.lineAt(state.selection.main.head);
  const indent = /^[\t ]*/.exec(line.text)?.[0] ?? "";
  const insert = indent + "\n";
  v.dispatch({
    changes: { from: line.from, insert },
    selection: { anchor: line.from + indent.length },
    scrollIntoView: true,
  });
  return true;
}

/** 对标 IDEA Ctrl+/：按文件后缀切换单行或多行行注释 */
function toggleLineComment(v: EditorView, path: string): boolean {
  const ext = path.toLowerCase().split(".").pop() ?? "";
  let prefix = "//";
  if (["py", "sh", "bash", "yml", "yaml", "toml", "properties", "ini", "conf", "dockerfile"].includes(ext)) {
    prefix = "#";
  } else if (ext === "sql") {
    prefix = "--";
  } else if (["xml", "pom", "html", "htm", "svg", "vue", "xsd", "wsdl"].includes(ext)) {
    const { state } = v;
    const sel = state.selection.main;
    const line = state.doc.lineAt(sel.from);
    const trimmed = line.text.trim();
    const indent = line.text.slice(0, line.text.length - line.text.trimStart().length);
    if (trimmed.startsWith("<!--") && trimmed.endsWith("-->")) {
      const inner = trimmed.slice(4, -3).trim();
      v.dispatch({ changes: { from: line.from, to: line.to, insert: indent + inner } });
    } else {
      v.dispatch({ changes: { from: line.from, to: line.to, insert: `${indent}<!-- ${trimmed} -->` } });
    }
    return true;
  }
  const { state } = v;
  const sel = state.selection.main;
  const first = state.doc.lineAt(sel.from).number;
  const last = state.doc.lineAt(sel.to).number;
  const esc = prefix.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const commentRe = new RegExp(`^(\\s*)${esc}\\s?`);
  let allCommented = true;
  for (let n = first; n <= last; n++) {
    const txt = state.doc.line(n).text;
    if (txt.trim() && !commentRe.test(txt)) {
      allCommented = false;
      break;
    }
  }
  const changes: { from: number; to?: number; insert: string }[] = [];
  for (let n = first; n <= last; n++) {
    const line = state.doc.line(n);
    if (!line.text.trim()) continue;
    if (allCommented) {
      const m = commentRe.exec(line.text);
      if (m) {
        changes.push({ from: line.from + m[1].length, to: line.from + m[0].length, insert: "" });
      }
    } else {
      const indentLen = line.text.length - line.text.trimStart().length;
      changes.push({ from: line.from + indentLen, insert: `${prefix} ` });
    }
  }
  if (changes.length) v.dispatch({ changes });
  return true;
}

/** IDEA Ctrl+Shift+/：按语言切换块注释 */
function toggleBlockComment(v: EditorView, path: string): boolean {
  const ext = path.toLowerCase().split(".").pop() ?? "";
  const isXml = ["xml", "pom", "html", "htm", "svg", "vue", "xsd", "wsdl"].includes(ext);
  const open = isXml ? "<!--" : "/*";
  const close = isXml ? "-->" : "*/";
  const { state } = v;
  const sel = state.selection.main;
  const from = sel.empty ? state.doc.lineAt(sel.from).from : sel.from;
  const to = sel.empty ? state.doc.lineAt(sel.from).to : sel.to;
  const raw = state.sliceDoc(from, to);
  const trimmed = raw.trim();
  if (trimmed.startsWith(open) && trimmed.endsWith(close) && trimmed.length >= open.length + close.length) {
    const lead = raw.slice(0, raw.indexOf(open));
    const tail = raw.slice(raw.lastIndexOf(close) + close.length);
    const inner = trimmed.slice(open.length, trimmed.length - close.length).trim();
    const replaced = lead + inner + tail;
    v.dispatch({
      changes: { from, to, insert: replaced },
      selection: { anchor: from, head: from + replaced.length },
    });
    return true;
  }
  const wrapped = `${open} ${raw} ${close}`;
  v.dispatch({
    changes: { from, to, insert: wrapped },
    selection: { anchor: from, head: from + wrapped.length },
  });
  return true;
}

/** IDEA Ctrl+Shift+U：选区（或光标所在词）大小写切换 */
function toggleCase(v: EditorView): boolean {
  const { state } = v;
  let { from, to } = state.selection.main;
  if (from === to) {
    const line = state.doc.lineAt(from);
    const rel = from - line.from;
    const isWord = (ch: string) => /[\p{L}\p{N}_$]/u.test(ch);
    let l = rel;
    while (l > 0 && isWord(line.text[l - 1])) l--;
    let r = rel;
    while (r < line.text.length && isWord(line.text[r])) r++;
    if (l === r) return false;
    from = line.from + l;
    to = line.from + r;
  }
  const text = state.sliceDoc(from, to);
  const next = text === text.toUpperCase() ? text.toLowerCase() : text.toUpperCase();
  v.dispatch({
    changes: { from, to, insert: next },
    selection: { anchor: from, head: from + next.length },
  });
  return true;
}

/** IDEA Ctrl+Shift+J：智能合并当前行与下一行 */
function joinLines(v: EditorView): boolean {
  const { state } = v;
  const sel = state.selection.main;
  const cur = state.doc.lineAt(sel.from);
  if (cur.number >= state.doc.lines) return false;
  const next = state.doc.line(cur.number + 1);
  const nextTrim = next.text.trimStart();
  const sep = cur.text.trimEnd().length > 0 && nextTrim.length > 0 ? " " : "";
  const curTrimLen = cur.text.trimEnd().length;
  const from = cur.from + curTrimLen;
  const to = next.from + (next.text.length - nextTrim.length);
  v.dispatch({
    changes: { from, to, insert: sep },
    selection: { anchor: from + sep.length },
    scrollIntoView: true,
  });
  return true;
}

/** IDEA Ctrl+Alt+L：快速整理缩进（有选区整理选区，无选区整理整篇） */
export function reformatIndent(v: EditorView): boolean {
  const sel = v.state.selection.main;
  if (sel.empty) {
    const origHead = sel.head;
    v.dispatch({ selection: { anchor: 0, head: v.state.doc.length } });
    indentSelection(v);
    const clamped = Math.min(origHead, v.state.doc.length);
    v.dispatch({ selection: { anchor: clamped }, scrollIntoView: true });
    return true;
  }
  return indentSelection(v);
}

/**
 * 仿 IDEA 语义递进扩选 / 缩选（Alt+Shift+→ / Alt+Shift+←）：
 * 光标 → 标识符 → 点链表达 → 引号/括号内容 → 含括号完整项 → 当前行 → 外层花括号块 → 整篇文档。
 */
const expandStackMap = new WeakMap<EditorView, { from: number; to: number }[]>();

function findEnclosingPair(
  doc: string,
  from: number,
  to: number,
  openCh: string,
  closeCh: string,
): { innerFrom: number; innerTo: number; outerFrom: number; outerTo: number } | null {
  let depth = 0;
  let l = -1;
  for (let i = from - 1; i >= 0; i--) {
    const ch = doc[i];
    if (ch === closeCh && openCh !== closeCh) depth++;
    else if (ch === openCh) {
      if (depth === 0) {
        l = i;
        break;
      }
      depth--;
    }
  }
  if (l < 0) return null;
  depth = 0;
  let r = -1;
  for (let i = to; i < doc.length; i++) {
    const ch = doc[i];
    if (ch === openCh && openCh !== closeCh) depth++;
    else if (ch === closeCh) {
      if (depth === 0) {
        r = i;
        break;
      }
      depth--;
    }
  }
  if (r < 0) return null;
  return { innerFrom: l + 1, innerTo: r, outerFrom: l, outerTo: r + 1 };
}

function expandSemanticSelection(v: EditorView): boolean {
  const { state } = v;
  const doc = state.doc.toString();
  const sel = state.selection.main;
  const curFrom = sel.from;
  const curTo = sel.to;
  const candidates: { from: number; to: number }[] = [];

  const isIdent = (ch: string) => /[\p{L}\p{N}_$]/u.test(ch);
  const isChain = (ch: string) => /[\p{L}\p{N}_$.]/u.test(ch);

  // 1. 当前单词
  if (curFrom === curTo) {
    let l = curFrom;
    let r = curTo;
    if (l > 0 && !isIdent(doc[l] ?? "") && isIdent(doc[l - 1] ?? "")) l--;
    if (isIdent(doc[l] ?? "")) {
      while (l > 0 && isIdent(doc[l - 1])) l--;
      r = l + 1;
      while (r < doc.length && isIdent(doc[r])) r++;
      candidates.push({ from: l, to: r });
    }
  }

  // 2. 点链表达式（如 this.userService.findById）
  {
    let l = curFrom;
    let r = curTo;
    while (l > 0 && isChain(doc[l - 1])) l--;
    while (r < doc.length && isChain(doc[r])) r++;
    if (l < curFrom || r > curTo) candidates.push({ from: l, to: r });
  }

  // 3. 外层引号 / 括号 / 中括号 / 花括号（先内容，再含分隔符）
  for (const [op, cl] of [
    ['"', '"'],
    ["'", "'"],
    ["`", "`"],
    ["(", ")"],
    ["[", "]"],
    ["{", "}"],
  ] as const) {
    const p = findEnclosingPair(doc, curFrom, curTo, op, cl);
    if (!p) continue;
    if (p.innerFrom < curFrom || p.innerTo > curTo) {
      candidates.push({ from: p.innerFrom, to: p.innerTo });
    }
    if (p.outerFrom < curFrom || p.outerTo > curTo) {
      candidates.push({ from: p.outerFrom, to: p.outerTo });
    }
  }

  // 4. 当前非空行内容 & 整行 & 全文
  const line = state.doc.lineAt(curFrom);
  const trimStart = line.from + (line.text.length - line.text.trimStart().length);
  const trimEnd = line.from + line.text.trimEnd().length;
  if (trimStart <= curFrom && trimEnd >= curTo && (trimStart < curFrom || trimEnd > curTo)) {
    candidates.push({ from: trimStart, to: trimEnd });
  }
  if (line.from <= curFrom && line.to >= curTo && (line.from < curFrom || line.to > curTo)) {
    candidates.push({ from: line.from, to: line.to });
  }
  if (curFrom > 0 || curTo < doc.length) {
    candidates.push({ from: 0, to: doc.length });
  }

  // 选出严格大于当前选区的最小候选
  const valid = candidates.filter(
    (c) => c.from <= curFrom && c.to >= curTo && c.to - c.from > curTo - curFrom,
  );
  if (!valid.length) return false;
  valid.sort((a, b) => a.to - a.from - (b.to - b.from));
  const best = valid[0];

  const stack = expandStackMap.get(v) ?? [];
  stack.push({ from: curFrom, to: curTo });
  if (stack.length > 24) stack.shift();
  expandStackMap.set(v, stack);

  v.dispatch({
    selection: { anchor: best.from, head: best.to },
    scrollIntoView: true,
  });
  return true;
}

function shrinkSemanticSelection(v: EditorView): boolean {
  const stack = expandStackMap.get(v);
  if (!stack || !stack.length) return false;
  const prev = stack.pop()!;
  const maxLen = v.state.doc.length;
  v.dispatch({
    selection: { anchor: Math.min(prev.from, maxLen), head: Math.min(prev.to, maxLen) },
    scrollIntoView: true,
  });
  return true;
}

/** IDEA Ctrl+R：打开查找/替换栏并聚焦替换输入框 */
function openReplacePanel(v: EditorView): boolean {
  openSearchPanel(v);
  requestAnimationFrame(() => {
    const inp = v.dom.querySelector<HTMLInputElement>('.cm-search input[name="replace"]');
    inp?.focus();
    inp?.select();
  });
  return true;
}

export function createIdeaKeymapExtension(opts: IdeaKeymapOpts): Extension {
  const bindings = [
    // 文件内查找 / 替换（代码与 Markdown 均支持）
    { key: "Mod-f", run: openSearchPanel, preventDefault: true },
    { key: "Mod-r", run: openReplacePanel, preventDefault: true },
    { key: "F3", run: findNext },
    { key: "Shift-F3", run: findPrevious },
    // 行操作（IDEA + VSCode 双习惯兼容）
    { key: "Home", run: (v: EditorView) => smartHome(v, false), preventDefault: true },
    { key: "Shift-Home", run: (v: EditorView) => smartHome(v, true), preventDefault: true },
    { key: "Backspace", run: smartIndentBackspace },
    { key: "Mod-d", run: duplicateLineOrSelection, preventDefault: true },
    { key: "Mod-y", run: deleteLine, preventDefault: true },
    { key: "Shift-Enter", run: startNewLineBelow, preventDefault: true },
    { key: "Mod-Alt-Enter", run: startNewLineAbove, preventDefault: true },
    { key: "Alt-Shift-ArrowUp", run: moveLineUp, preventDefault: true },
    { key: "Alt-Shift-ArrowDown", run: moveLineDown, preventDefault: true },
    { key: "Alt-ArrowUp", run: moveLineUp, preventDefault: true },
    { key: "Alt-ArrowDown", run: moveLineDown, preventDefault: true },
    { key: "Alt-j", run: selectNextOccurrence, preventDefault: true },
    { key: "Mod-Shift-l", run: selectNextOccurrence, preventDefault: true },
    { key: "Mod-Shift-u", run: toggleCase, preventDefault: true },
    { key: "Mod-Shift-j", run: joinLines, preventDefault: true },
    { key: "Alt-Shift-ArrowRight", run: expandSemanticSelection, preventDefault: true },
    { key: "Alt-Shift-ArrowLeft", run: shrinkSemanticSelection, preventDefault: true },
    ...(opts.isMd
      ? []
      : [
          // 代码文件专属 IDEA 快捷键与括号回车展开
          { key: "Enter", run: smartBracketEnter },
          { key: "Mod-/", run: (v: EditorView) => toggleLineComment(v, opts.getPath()), preventDefault: true },
          { key: "Mod-Shift-/", run: (v: EditorView) => toggleBlockComment(v, opts.getPath()), preventDefault: true },
          { key: "Mod-Alt-l", run: reformatIndent, preventDefault: true },
          { key: "Mod--", run: foldCode, preventDefault: true },
          { key: "Mod-=", run: unfoldCode, preventDefault: true },
          { key: "Mod-Shift--", run: foldAll, preventDefault: true },
          { key: "Mod-Shift-=", run: unfoldAll, preventDefault: true },
          ...(opts.onGotoDef
            ? [
                { key: "Mod-b", run: opts.onGotoDef, preventDefault: true },
                { key: "F4", run: opts.onGotoDef, preventDefault: true },
                { key: "F12", run: opts.onGotoDef, preventDefault: true },
              ]
            : []),
          ...(opts.onFindUsages ? [{ key: "Alt-F7", run: opts.onFindUsages, preventDefault: true }] : []),
          ...(opts.onNavBack
            ? [
                { key: "Alt-ArrowLeft", run: () => opts.onNavBack!(), preventDefault: true },
                { key: "Mod-Alt-ArrowLeft", run: () => opts.onNavBack!(), preventDefault: true },
              ]
            : []),
          ...(opts.onNavForward
            ? [
                { key: "Alt-ArrowRight", run: () => opts.onNavForward!(), preventDefault: true },
                { key: "Mod-Alt-ArrowRight", run: () => opts.onNavForward!(), preventDefault: true },
              ]
            : []),
        ]),
  ];

  return [
    search({ top: true }),
    ...(opts.isMd ? [] : [highlightSelectionMatches({ minSelectionLength: 2 })]),
    keymap.of(bindings),
  ];
}
