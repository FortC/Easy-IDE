import { RangeSetBuilder, type Extension } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, keymap, type DecorationSet } from "@codemirror/view";
import { autocompletion, type CompletionContext, type CompletionResult } from "@codemirror/autocomplete";
import { isNoiseTag } from "./tagFilter";
import { api } from "../../ipc/tauri";
import { useNotesIndexStore } from "../../stores/notesIndex";
import { tf } from "../../i18n";

const reMark = /!?\[\[[^\[\]\n]+\]\]|#[\p{L}\p{N}_][\p{L}\p{N}_/-]*|==[^=\n]+==/gu;

function buildDeco(v: EditorView): DecorationSet {
  const b = new RangeSetBuilder<Decoration>();
  const doc = v.state.doc;
  for (const { from, to } of v.visibleRanges) {
    const startLineNo = doc.lineAt(from).number;
    let inFence = false;
    let fenceChar = "";
    const scanStart = Math.max(1, startLineNo - 400);
    for (let ln = scanStart; ln < startLineNo; ln++) {
      const t = doc.line(ln).text.replace(/^[ \t>]+/, "");
      if (/^(`{3,}|~{3,})/.test(t)) {
        const ch = t[0];
        if (!inFence) {
          inFence = true;
          fenceChar = ch;
        } else if (ch === fenceChar) {
          inFence = false;
        }
      }
    }
    const endLineNo = doc.lineAt(to).number;
    for (let ln = startLineNo; ln <= endLineNo; ln++) {
      const line = doc.line(ln);
      const trimmed = line.text.replace(/^[ \t>]+/, "");
      if (/^(`{3,}|~{3,})/.test(trimmed)) {
        const ch = trimmed[0];
        if (!inFence) {
          inFence = true;
          fenceChar = ch;
        } else if (ch === fenceChar) {
          inFence = false;
        }
        continue;
      }
      if (inFence) continue;
      const text = line.text;
      let m: RegExpExecArray | null;
      reMark.lastIndex = 0;
      while ((m = reMark.exec(text))) {
        const idx = m.index;
        const tok = m[0];
        const s = line.from + idx;
        if (tok.startsWith("#")) {
          if (idx > 0 && !/[\s\u3000，。；、（）【】《》「」『』(\[{-]/.test(text[idx - 1])) {
            continue;
          }
          const tag = tok.slice(1).replace(/\/+$/, "");
          const nextCh = text[idx + tok.length] ?? "";
          if (isNoiseTag(tag, nextCh)) continue;
        }
        let deco: Decoration;
        if (tok.startsWith("![[")) deco = Decoration.mark({ class: "cm-embed-mark" });
        else if (tok.startsWith("[[")) deco = Decoration.mark({ class: "cm-wikilink" });
        else if (tok.startsWith("==")) deco = Decoration.mark({ class: "cm-mark" });
        else deco = Decoration.mark({ class: "cm-mdtag" });
        b.add(s, s + tok.length, deco);
      }
    }
  }
  return b.finish();
}

function mdSmartEnter(v: EditorView): boolean {
  const { state } = v;
  const sel = state.selection.main;
  if (!sel.empty) return false;
  const line = state.doc.lineAt(sel.head);
  if (sel.head < line.to) return false;
  const text = line.text;
  const taskM = /^(\s*[-*+]\s+)\[[ xX]\](\s+)(.*)$/.exec(text);
  if (taskM) {
    if (!taskM[3].trim()) {
      v.dispatch({ changes: { from: line.from, to: line.to, insert: "" }, selection: { anchor: line.from } });
      return true;
    }
    const ins = `\n${taskM[1]}[ ] `;
    v.dispatch({ changes: { from: sel.head, insert: ins }, selection: { anchor: sel.head + ins.length } });
    return true;
  }
  const ulM = /^(\s*[-*+]\s+)(.*)$/.exec(text);
  if (ulM) {
    if (!ulM[2].trim()) {
      v.dispatch({ changes: { from: line.from, to: line.to, insert: "" }, selection: { anchor: line.from } });
      return true;
    }
    const ins = `\n${ulM[1]}`;
    v.dispatch({ changes: { from: sel.head, insert: ins }, selection: { anchor: sel.head + ins.length } });
    return true;
  }
  const olM = /^(\s*)(\d+)\.(\s+)(.*)$/.exec(text);
  if (olM) {
    if (!olM[4].trim()) {
      v.dispatch({ changes: { from: line.from, to: line.to, insert: "" }, selection: { anchor: line.from } });
      return true;
    }
    const ins = `\n${olM[1]}${Number(olM[2]) + 1}.${olM[3]}`;
    v.dispatch({ changes: { from: sel.head, insert: ins }, selection: { anchor: sel.head + ins.length } });
    return true;
  }
  const qM = /^(\s*>\s?)(.*)$/.exec(text);
  if (qM) {
    if (!qM[2].trim()) {
      v.dispatch({ changes: { from: line.from, to: line.to, insert: "" }, selection: { anchor: line.from } });
      return true;
    }
    const ins = `\n${qM[1]}`;
    v.dispatch({ changes: { from: sel.head, insert: ins }, selection: { anchor: sel.head + ins.length } });
    return true;
  }
  return false;
}

const markPlugin = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(v: EditorView) {
      this.decorations = buildDeco(v);
    }
    update(u: { docChanged: boolean; viewportChanged: boolean; view: EditorView }) {
      if (u.docChanged || u.viewportChanged) this.decorations = buildDeco(u.view);
    }
  },
  { decorations: (v) => v.decorations },
);

const pasteHandler = EditorView.domEventHandlers({
  paste(event, v) {
    const items = event.clipboardData?.items;
    if (!items) return false;
    for (const item of Array.from(items)) {
      if (item.type.startsWith("image/")) {
        const file = item.getAsFile();
        if (!file) continue;
        event.preventDefault();
        const ext = (file.name.split(".").pop() || "png").toLowerCase();
        file.arrayBuffer().then(async (buf) => {
          const rel = await api.saveImage(Array.from(new Uint8Array(buf)), ext);
          v.dispatch({
            changes: {
              from: v.state.selection.main.head,
              insert: `![](${rel})`,
            },
          });
        });
        return true;
      }
    }
    return false;
  },
});

export function createMdEditorExtensions(): Extension[] {
  const indexStore = useNotesIndexStore();
  const noteCompletion = (ctx: CompletionContext): CompletionResult | null => {
    const before = ctx.state.doc.sliceString(Math.max(0, ctx.pos - 2), ctx.pos);
    if (before !== "[[") return null;
    return {
      from: ctx.pos,
      options: indexStore.linkSuggestions.map((s) => ({
        label: s.label,
        apply: s.label + "]]",
        detail: s.path,
        type: "text",
      })),
      validFor: /^[^\[\]]*$/,
    };
  };
  const tagCompletion = (ctx: CompletionContext): CompletionResult | null => {
    const word = ctx.matchBefore(/#[\p{L}\p{N}_/-]+/u);
    if (!word) return null;
    if (word.from === word.to && !ctx.explicit) return null;
    return {
      from: word.from,
      options: indexStore.tags.map((it) => ({
        label: "#" + it.tag,
        detail: tf("se.nNotes", { n: it.count }),
        type: "text",
      })),
      validFor: /^#[\p{L}\p{N}_/-]*$/u,
    };
  };
  return [
    keymap.of([{ key: "Enter", run: (v: EditorView) => mdSmartEnter(v) }]),
    markPlugin,
    autocompletion({
      override: [(ctx) => noteCompletion(ctx) ?? tagCompletion(ctx)],
    }),
    pasteHandler,
  ];
}
