// 代码配色主题注册表 —— 语法高亮色值的唯一来源（UI 色值仍走 theme.css）。
// 每套主题产出一组 --code-* CSS 变量挂到编辑器宿主元素上；
// 高亮样式与编辑器 chrome 统一引用这些变量，切换主题 = 重设变量，零重建。
import { Decoration, EditorView, ViewPlugin, WidgetType, type DecorationSet, type ViewUpdate } from "@codemirror/view";
import { HighlightStyle, syntaxHighlighting, syntaxTree } from "@codemirror/language";
import { highlightTree, tagHighlighter, tags } from "@lezer/highlight";
import { EditorState, type Extension, type Range } from "@codemirror/state";
import { t } from "../i18n";

/** 一套主题的全部色值 */
export interface CodeThemeColors {
  bg: string;
  fg: string;
  gutterFg: string;
  border: string;
  line: string;
  selection: string;
  cursor: string;
  bracket: string;
  comment: string;
  keyword: string;
  keyword2: string;
  str: string;
  escape: string;
  regexp: string;
  number: string;
  type: string;
  func: string;
  variable: string;
  constant: string;
  operator: string;
  punctuation: string;
  meta: string;
  tag: string;
  attr: string;
  invalid: string;
  link: string;
  heading: string;
}

export interface CodeTheme {
  key: string;
  label: () => string;
  /** 深/浅，影响编辑器 dark 标记与选择逻辑 */
  mode: "dark" | "light";
  colors: CodeThemeColors;
  /** 设置页色块预览：[背景, 关键字, 字符串, 类型, 注释] */
  swatch: [string, string, string, string, string];
}

/** 内置 5 套：两深、两浅、一高对比 */
export const CODE_THEMES: CodeTheme[] = [
  {
    key: "deep",
    label: () => t("ct.deep"),
    mode: "dark",
    swatch: ["#1e1e1e", "#c586c0", "#ce9178", "#4ec9b0", "#6a9955"],
    colors: {
      bg: "#1e1e1e",
      fg: "#d4d4d4",
      gutterFg: "#858585",
      border: "#333333",
      line: "#262626",
      selection: "#264f78",
      cursor: "#c5c5c5",
      bracket: "#3a3d41",
      comment: "#6a9955",
      keyword: "#c586c0",
      keyword2: "#569cd6",
      str: "#ce9178",
      escape: "#d7ba7d",
      regexp: "#d16969",
      number: "#b5cea8",
      type: "#4ec9b0",
      func: "#dcdcaa",
      variable: "#9cdcfe",
      constant: "#4fc1ff",
      operator: "#d4d4d4",
      punctuation: "#d4d4d4",
      meta: "#dcdcaa",
      tag: "#569cd6",
      attr: "#9cdcfe",
      invalid: "#f44747",
      link: "#569cd6",
      heading: "#569cd6",
    },
  },
  {
    key: "midnight",
    label: () => t("ct.midnight"),
    mode: "dark",
    swatch: ["#1a1b26", "#bb9af7", "#9ece6a", "#2ac3de", "#565f89"],
    colors: {
      bg: "#1a1b26",
      fg: "#c0caf5",
      gutterFg: "#565f89",
      border: "#2a2e3f",
      line: "#20222e",
      selection: "#33467c",
      cursor: "#c0caf5",
      bracket: "#3b4261",
      comment: "#565f89",
      keyword: "#bb9af7",
      keyword2: "#7aa2f7",
      str: "#9ece6a",
      escape: "#89ddff",
      regexp: "#ff9e64",
      number: "#ff9e64",
      type: "#2ac3de",
      func: "#7dcfff",
      variable: "#c0caf5",
      constant: "#ff9e64",
      operator: "#89ddff",
      punctuation: "#a9b1d6",
      meta: "#7aa2f7",
      tag: "#f7768e",
      attr: "#73daca",
      invalid: "#f7768e",
      link: "#73daca",
      heading: "#7aa2f7",
    },
  },
  {
    key: "paper",
    label: () => t("ct.paper"),
    mode: "light",
    swatch: ["#ffffff", "#cf222e", "#0a3069", "#8250df", "#6e7781"],
    colors: {
      bg: "#ffffff",
      fg: "#24292f",
      gutterFg: "#6e7781",
      border: "#d0d7de",
      line: "#f6f8fa",
      selection: "#b6e3ff",
      cursor: "#24292f",
      bracket: "#fff8c5",
      comment: "#6e7781",
      keyword: "#cf222e",
      keyword2: "#cf222e",
      str: "#0a3069",
      escape: "#0a3069",
      regexp: "#a40e26",
      number: "#0550ae",
      type: "#8250df",
      func: "#8250df",
      variable: "#953800",
      constant: "#0550ae",
      operator: "#cf222e",
      punctuation: "#57606a",
      meta: "#8250df",
      tag: "#116329",
      attr: "#0550ae",
      invalid: "#82071e",
      link: "#0969da",
      heading: "#0550ae",
    },
  },
  {
    key: "warm",
    label: () => t("ct.warm"),
    mode: "light",
    swatch: ["#fdf6e3", "#cb4b16", "#2aa198", "#268bd2", "#93a1a1"],
    colors: {
      bg: "#fdf6e3",
      fg: "#586e75",
      gutterFg: "#93a1a1",
      border: "#eee8d5",
      line: "#eee8d5",
      selection: "#eee8d5",
      cursor: "#586e75",
      bracket: "#eee8d5",
      comment: "#93a1a1",
      keyword: "#cb4b16",
      keyword2: "#cb4b16",
      str: "#2aa198",
      escape: "#2aa198",
      regexp: "#dc322f",
      number: "#6c71c4",
      type: "#268bd2",
      func: "#b58900",
      variable: "#586e75",
      constant: "#6c71c4",
      operator: "#859900",
      punctuation: "#586e75",
      meta: "#b58900",
      tag: "#268bd2",
      attr: "#b58900",
      invalid: "#dc322f",
      link: "#268bd2",
      heading: "#268bd2",
    },
  },
  {
    key: "contrast",
    label: () => t("ct.contrast"),
    mode: "dark",
    swatch: ["#000000", "#ffe000", "#00e676", "#b388ff", "#76c776"],
    colors: {
      bg: "#000000",
      fg: "#ffffff",
      gutterFg: "#cccccc",
      border: "#666666",
      line: "#1f1f1f",
      selection: "#33445c",
      cursor: "#ffffff",
      bracket: "#ffe000",
      comment: "#76c776",
      keyword: "#ffe000",
      keyword2: "#ffb300",
      str: "#00e676",
      escape: "#ff8a80",
      regexp: "#ff8a80",
      number: "#40c4ff",
      type: "#b388ff",
      func: "#ff8a65",
      variable: "#ffffff",
      constant: "#40c4ff",
      operator: "#f5f5f5",
      punctuation: "#cfcfcf",
      meta: "#ff80ab",
      tag: "#4dd0e1",
      attr: "#ffd54f",
      invalid: "#ff1744",
      link: "#40c4ff",
      heading: "#ffe000",
    },
  },
];

/** 查询某代码配色的明暗归属（"auto" 或未知返回 null） */
export function codeThemeModeOf(pref: string): "dark" | "light" | null {
  if (!pref || pref === "auto") return null;
  return CODE_THEMES.find((th) => th.key === pref)?.mode ?? null;
}

/** 「跟随界面」：深色界面用深邃黑，浅色界面用亮白清爽；若固定配色与当前界面明暗相悖也自动跟随界面防黑白割裂 */
export function resolveCodeTheme(pref: string, uiTheme: string): CodeTheme {
  const targetMode = uiTheme === "light" ? "light" : "dark";
  if (!pref || pref === "auto") {
    return CODE_THEMES.find((th) => th.key === (targetMode === "light" ? "paper" : "deep")) ?? CODE_THEMES[0];
  }
  const hit = CODE_THEMES.find((th) => th.key === pref);
  if (!hit || hit.mode !== targetMode) {
    return CODE_THEMES.find((th) => th.key === (targetMode === "light" ? "paper" : "deep")) ?? CODE_THEMES[0];
  }
  return hit;
}

/** 把主题色值写成 --code-* 变量挂到宿主元素（md 模式传 null 清除，回落 UI 令牌） */
export function applyCodeThemeVars(el: HTMLElement | null, theme: CodeTheme | null) {
  if (!el) return;
  const map: Record<string, string> = {
    bg: "--code-bg",
    fg: "--code-fg",
    gutterFg: "--code-gutter-fg",
    border: "--code-border",
    line: "--code-line",
    selection: "--code-selection",
    cursor: "--code-cursor",
    bracket: "--code-bracket",
    comment: "--code-comment",
    keyword: "--code-kw",
    keyword2: "--code-kw2",
    str: "--code-str",
    escape: "--code-esc",
    regexp: "--code-re",
    number: "--code-num",
    type: "--code-type",
    func: "--code-func",
    variable: "--code-var",
    constant: "--code-const",
    operator: "--code-op",
    punctuation: "--code-punct",
    meta: "--code-meta",
    tag: "--code-tag",
    attr: "--code-attr",
    invalid: "--code-invalid",
    link: "--code-link",
    heading: "--code-heading",
  };
  for (const [key, cssVar] of Object.entries(map)) {
    const v = theme ? theme.colors[key as keyof CodeThemeColors] : "";
    if (v) el.style.setProperty(cssVar, v);
    else el.style.removeProperty(cssVar);
  }
  // 注释灰底 + 缩进参考线：深色用白色微透明、浅色用中性灰微透明，高对比加深一档；半透明不盖住选区与当前行
  if (theme) {
    const bg =
      theme.key === "contrast"
        ? "rgba(255,255,255,0.13)"
        : theme.mode === "dark"
          ? "rgba(255,255,255,0.055)"
          : "rgba(110,119,129,0.10)";
    const guide =
      theme.key === "contrast"
        ? "rgba(255,255,255,0.20)"
        : theme.mode === "dark"
          ? "rgba(255,255,255,0.075)"
          : "rgba(110,119,129,0.16)";
    el.style.setProperty("--code-comment-bg", bg);
    el.style.setProperty("--code-guide", guide);
    el.dataset.codeThemeMode = theme.mode;
  } else {
    el.style.removeProperty("--code-comment-bg");
    el.style.removeProperty("--code-guide");
    delete el.dataset.codeThemeMode;
  }
}

// ---- 编辑器视觉增强（仅扫可见视口 visibleRanges，超长压缩行自动跳过，保持 60fps） ----
// 1. 注释灰底：整行注释铺满整行，行尾注释仅注释段上底
// 2. TODO / FIXME / BUG / HACK / WARN / NOTE 注释内高亮胶囊
// 3. 缩进参考线（精确对齐 monospace 列宽，不破坏注释灰底/VCS 行高亮叠层）
// 4. 颜色字面量（#rgb/#rrggbb/#rrggbbaa / rgb() / rgba()）行内色块预览
const MAX_VISUAL_LINE_LEN = 2000;
const commentHighlighter = tagHighlighter([{ tag: tags.comment, class: "cm-cmt" }]);
const commentLineDeco = Decoration.line({ class: "cm-cmt-line" });
const commentInlineDeco = Decoration.mark({ class: "cm-cmt-inline" });
const indentGuideDeco = Decoration.mark({ class: "cm-ig" });
const todoDecos: Record<string, Decoration> = {
  todo: Decoration.mark({ class: "cm-cmt-tag is-todo" }),
  fix: Decoration.mark({ class: "cm-cmt-tag is-fix" }),
  warn: Decoration.mark({ class: "cm-cmt-tag is-warn" }),
  note: Decoration.mark({ class: "cm-cmt-tag is-note" }),
};

const TODO_RE = /\b(TODO|FIXME|BUG|XXX|HACK|WARN|WARNING|NOTE|PERF|OPTIMIZE)\b(?:\([^)\n]{1,24}\))?:?/g;
const COLOR_RE = /(?<![\w$])(#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})(?![0-9a-fA-F\w])|rgba?\(\s*\d{1,3}\s*,\s*\d{1,3}\s*,\s*\d{1,3}(?:\s*,\s*(?:0|1|0?\.\d+))?\s*\))/g;

function todoKindOf(word: string): string {
  if (word === "FIXME" || word === "BUG" || word === "XXX") return "fix";
  if (word === "HACK" || word === "WARN" || word === "WARNING") return "warn";
  if (word === "NOTE") return "note";
  return "todo";
}

function isValidRgbColor(raw: string): boolean {
  if (raw[0] === "#") return true;
  const nums = raw.match(/\d+/g);
  if (!nums || nums.length < 3) return false;
  return Number(nums[0]) <= 255 && Number(nums[1]) <= 255 && Number(nums[2]) <= 255;
}

class ColorSwatchWidget extends WidgetType {
  constructor(readonly color: string) {
    super();
  }
  eq(other: ColorSwatchWidget): boolean {
    return this.color === other.color;
  }
  toDOM(): HTMLElement {
    const el = document.createElement("span");
    el.className = "cm-color-swatch";
    el.style.backgroundColor = this.color;
    el.title = this.color;
    el.setAttribute("aria-hidden", "true");
    return el;
  }
  ignoreEvent(): boolean {
    return true;
  }
}

function buildCodeVisualDecos(view: EditorView): DecorationSet {
  const { state } = view;
  const doc = state.doc;
  const tree = syntaxTree(state);
  const tabSize = Math.max(2, state.facet(EditorState.tabSize) || 2);
  const ranges: Range<Decoration>[] = [];

  // 1. 从语法树提取可见范围内的注释段
  const spans: Array<[number, number]> = [];
  for (const r of view.visibleRanges) {
    highlightTree(
      tree,
      commentHighlighter,
      (from, to) => {
        const last = spans[spans.length - 1];
        if (last && from <= last[1]) last[1] = Math.max(last[1], to);
        else spans.push([from, to]);
      },
      r.from,
      r.to,
    );
  }

  const seenLine = new Set<number>();
  for (const [from, to] of spans) {
    let pos = from;
    while (pos < to) {
      const line = doc.lineAt(pos);
      const segFrom = Math.max(from, line.from);
      const segTo = Math.min(to, line.to);
      const whole =
        doc.sliceString(line.from, segFrom).trim() === "" && doc.sliceString(segTo, line.to).trim() === "";
      if (whole) {
        if (!seenLine.has(line.from)) {
          seenLine.add(line.from);
          ranges.push(commentLineDeco.range(line.from));
        }
      } else if (segTo > segFrom) {
        ranges.push(commentInlineDeco.range(segFrom, segTo));
      }
      // 2. 注释内 TODO / FIXME / HACK / NOTE 标签高亮
      if (segTo > segFrom && segTo - segFrom <= MAX_VISUAL_LINE_LEN) {
        const segText = doc.sliceString(segFrom, segTo);
        TODO_RE.lastIndex = 0;
        let m: RegExpExecArray | null;
        while ((m = TODO_RE.exec(segText)) !== null) {
          const deco = todoDecos[todoKindOf(m[1])];
          ranges.push(deco.range(segFrom + m.index, segFrom + m.index + m[0].length));
        }
      }
      pos = line.to + 1;
    }
  }

  // 3 & 4. 缩进参考线 + 颜色字面量色块（仅遍历可见行，过滤超长压缩行）
  const visitedLines = new Set<number>();
  for (const r of view.visibleRanges) {
    let lineNo = doc.lineAt(r.from).number;
    const endLine = doc.lineAt(r.to).number;
    for (; lineNo <= endLine; lineNo++) {
      if (visitedLines.has(lineNo)) continue;
      visitedLines.add(lineNo);
      const line = doc.line(lineNo);
      const text = line.text;
      if (!text || text.length > MAX_VISUAL_LINE_LEN) continue;

      // 缩进参考线：统计前导空格/Tab，逐缩进层级加 1px 淡竖线（仅对非空行绘制）
      let wsEnd = 0;
      while (wsEnd < text.length && (text.charCodeAt(wsEnd) === 32 || text.charCodeAt(wsEnd) === 9)) {
        wsEnd++;
      }
      if (wsEnd > 0 && wsEnd < text.length) {
        if (text.charCodeAt(0) === 9) {
          for (let i = 0; i < wsEnd && text.charCodeAt(i) === 9; i++) {
            ranges.push(indentGuideDeco.range(line.from + i, line.from + i + 1));
          }
        } else if (wsEnd >= tabSize) {
          // 优先识别 2 或 4 空格缩进，避免 2 空格文件在 tabSize=4 下漏画奇数层
          const step = tabSize === 4 && wsEnd % 4 === 2 ? 2 : tabSize;
          for (let i = 0; i + step <= wsEnd; i += step) {
            ranges.push(indentGuideDeco.range(line.from + i, line.from + i + 1));
          }
        }
      }

      // 颜色字面量色块预览：仅在包含 `#` 或 `rgb` 时执行正则，零无效正则开销
      if (text.includes("#") || text.includes("rgb")) {
        COLOR_RE.lastIndex = 0;
        let cm: RegExpExecArray | null;
        let swatches = 0;
        while ((cm = COLOR_RE.exec(text)) !== null) {
          const val = cm[1];
          if (!isValidRgbColor(val)) continue;
          // 行首 `#xxx` 通常是 properties/yaml/python 注释（如 #add / #def），或紧跟 `=` 的注释键，不做色块误判
          if (val[0] === "#" && (cm.index === wsEnd || text[cm.index + val.length] === "=")) continue;
          ranges.push(
            Decoration.widget({ widget: new ColorSwatchWidget(val), side: -1 }).range(
              line.from + cm.index,
            ),
          );
          if (++swatches >= 8) break;
        }
      }
    }
  }

  return Decoration.set(ranges, true);
}

const codeVisualsPlugin = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = buildCodeVisualDecos(view);
    }
    update(u: ViewUpdate) {
      if (u.docChanged || u.viewportChanged || syntaxTree(u.startState) !== syntaxTree(u.state)) {
        this.decorations = buildCodeVisualDecos(u.view);
      }
    }
  },
  { decorations: (v) => v.decorations },
);

/**
 * 代码文件的编辑器扩展：chrome + 语法高亮，全部引用 --code-* 变量。
 * 只给代码文件用（md 保持默认高亮 + UI 令牌）。
 */
export function codeThemeExtensions(): Extension[] {
  const chrome = EditorView.theme({
    "&": { backgroundColor: "var(--code-bg)", color: "var(--code-fg)" },
    ".cm-content": { caretColor: "var(--code-cursor)" },
    ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--code-cursor)" },
    ".cm-selectionBackground, &.cm-focused .cm-selectionBackground, .cm-content ::selection": {
      backgroundColor: "var(--code-selection)",
    },
    ".cm-activeLine": { backgroundColor: "var(--code-line)" },
    ".cm-gutters": {
      backgroundColor: "var(--code-bg)",
      color: "var(--code-gutter-fg)",
      borderRight: "1px solid var(--code-border)",
    },
    ".cm-activeLineGutter": { backgroundColor: "var(--code-line)", color: "var(--code-fg)" },
    ".cm-matchingBracket, &.cm-focused .cm-matchingBracket": {
      backgroundColor: "var(--code-bracket)",
      outline: "none",
    },
    ".cm-searchMatch": { backgroundColor: "var(--code-selection)" },
    ".cm-selectionMatch": {
      backgroundColor: "var(--code-selection)",
      outline: "1px solid var(--code-border)",
      borderRadius: "2px",
    },
    // 注释灰底用 background-image 叠层，不抢当前行与 VCS 的 background-color
    ".cm-cmt-line": {
      backgroundImage: "linear-gradient(var(--code-comment-bg), var(--code-comment-bg))",
    },
    ".cm-cmt-inline": {
      backgroundColor: "var(--code-comment-bg)",
      borderRadius: "3px",
      padding: "0 2px",
    },
    // 缩进参考线：inset 1px 左阴影，零宽度位移，完美贴齐等宽列
    ".cm-ig": {
      boxShadow: "inset 1px 0 0 var(--code-guide)",
    },
    // 注释内 TODO / FIXME / HACK / NOTE 醒目标注胶囊
    ".cm-cmt-tag": {
      fontStyle: "normal",
      fontWeight: "700",
      borderRadius: "3px",
      padding: "0 3px",
      letterSpacing: "0.02em",
    },
    ".cm-cmt-tag.is-todo": {
      backgroundColor: "var(--tag-todo-bg)",
      color: "var(--tag-todo-fg)",
    },
    ".cm-cmt-tag.is-fix": {
      backgroundColor: "var(--tag-fix-bg)",
      color: "var(--tag-fix-fg)",
    },
    ".cm-cmt-tag.is-warn": {
      backgroundColor: "var(--tag-warn-bg)",
      color: "var(--tag-warn-fg)",
    },
    ".cm-cmt-tag.is-note": {
      backgroundColor: "var(--tag-note-bg)",
      color: "var(--tag-note-fg)",
    },
    // 颜色字面量迷你色块预览
    ".cm-color-swatch": {
      display: "inline-block",
      width: "10px",
      height: "10px",
      marginRight: "4px",
      borderRadius: "2px",
      border: "1px solid var(--code-border)",
      verticalAlign: "-1px",
      pointerEvents: "none",
    },
  });

  const highlight = HighlightStyle.define([
    { tag: [tags.comment, tags.lineComment, tags.blockComment, tags.docComment], color: "var(--code-comment)", fontStyle: "italic" },
    {
      tag: [tags.keyword, tags.moduleKeyword, tags.definitionKeyword, tags.operatorKeyword, tags.modifier],
      color: "var(--code-kw)",
    },
    { tag: tags.controlKeyword, color: "var(--code-kw2)" },
    { tag: [tags.string, tags.special(tags.string)], color: "var(--code-str)" },
    { tag: tags.escape, color: "var(--code-esc)" },
    { tag: tags.regexp, color: "var(--code-re)" },
    { tag: [tags.number, tags.bool, tags.null, tags.atom], color: "var(--code-num)" },
    { tag: [tags.constant(tags.name), tags.standard(tags.name)], color: "var(--code-const)" },
    {
      tag: [tags.typeName, tags.className, tags.namespace, tags.definition(tags.typeName), tags.definition(tags.className)],
      color: "var(--code-type)",
    },
    {
      tag: [tags.function(tags.variableName), tags.function(tags.propertyName), tags.macroName],
      color: "var(--code-func)",
    },
    { tag: [tags.variableName, tags.propertyName, tags.labelName], color: "var(--code-var)" },
    {
      tag: [
        tags.operator,
        tags.derefOperator,
        tags.arithmeticOperator,
        tags.logicOperator,
        tags.bitwiseOperator,
        tags.compareOperator,
        tags.updateOperator,
        tags.definitionOperator,
        tags.typeOperator,
        tags.controlOperator,
      ],
      color: "var(--code-op)",
    },
    {
      tag: [tags.punctuation, tags.separator, tags.bracket, tags.angleBracket, tags.squareBracket, tags.paren, tags.brace],
      color: "var(--code-punct)",
    },
    { tag: [tags.meta, tags.annotation, tags.processingInstruction], color: "var(--code-meta)" },
    { tag: [tags.tagName, tags.angleBracket], color: "var(--code-tag)" },
    { tag: tags.attributeName, color: "var(--code-attr)" },
    { tag: tags.attributeValue, color: "var(--code-str)" },
    { tag: tags.self, color: "var(--code-kw2)" },
    { tag: tags.invalid, color: "var(--code-invalid)" },
    { tag: [tags.link, tags.url], color: "var(--code-link)" },
    { tag: tags.heading, color: "var(--code-heading)", fontWeight: "bold" },
  ]);

  return [chrome, syntaxHighlighting(highlight), codeVisualsPlugin];
}
