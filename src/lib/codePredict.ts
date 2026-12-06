/**
 * 人工编写代码时的行内 AI 代码预测（Ghost Text，按需懒加载，零首屏占用）。
 *
 * 交互对标 IDEA AI Assistant / Copilot：
 * - 仅在代码文件被人工键入修改时触发（550ms 去抖，绝不打断快速输入）；
 * - 自动避让本地符号补全弹窗（autocomplete 打开时不抢占 Tab / Esc）；
 * - 支持「顺着打字平滑前推」不闪烁；
 * - Tab 全量采纳、Ctrl+→ 单行按词/多行按行渐进采纳、Esc 取消、Alt+\ 手动触发。
 */
import { Prec, StateEffect, StateField, type Extension } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, WidgetType, keymap, type DecorationSet, type ViewUpdate } from "@codemirror/view";
import { completionStatus } from "@codemirror/autocomplete";
import { api } from "../ipc/tauri";

interface GhostState {
  pos: number;
  text: string;
}

const setGhost = StateEffect.define<GhostState | null>();

class GhostTextWidget extends WidgetType {
  constructor(readonly text: string) {
    super();
  }
  eq(other: GhostTextWidget): boolean {
    return this.text === other.text;
  }
  toDOM(): HTMLElement {
    const wrap = document.createElement("span");
    wrap.className = "cm-ghost-wrap";
    wrap.setAttribute("aria-hidden", "true");
    const span = document.createElement("span");
    span.className = "cm-ghost-text";
    span.textContent = this.text;
    wrap.appendChild(span);
    const kbd = document.createElement("span");
    kbd.className = "cm-ghost-tab";
    kbd.textContent = "Tab 采纳 · Ctrl+→ 逐词";
    wrap.appendChild(kbd);
    return wrap;
  }
  ignoreEvent(): boolean {
    return true;
  }
}

const ghostField = StateField.define<GhostState | null>({
  create: () => null,
  update(prev, tr) {
    for (const e of tr.effects) {
      if (e.is(setGhost)) return e.value;
    }
    if (!prev) return null;
    if (tr.docChanged) {
      // 若用户恰好顺着幽灵文字继续敲字，平滑截去已输入前缀而不闪烁
      let next: GhostState | null = null;
      let edits = 0;
      tr.changes.iterChanges((fromA, toA, _fromB, toB, inserted) => {
        edits++;
        if (edits > 1) {
          next = null;
          return;
        }
        const ins = inserted.toString();
        if (fromA === prev.pos && toA === prev.pos && ins.length > 0 && prev.text.startsWith(ins)) {
          const rest = prev.text.slice(ins.length);
          next = rest ? { pos: toB, text: rest } : null;
        }
      });
      return next;
    }
    if (tr.selection) {
      const sel = tr.state.selection.main;
      if (!sel.empty || sel.head !== prev.pos) return null;
    }
    return prev;
  },
  provide: (f) =>
    EditorView.decorations.from(f, (st): DecorationSet => {
      if (!st || !st.text) return Decoration.none;
      return Decoration.set([
        Decoration.widget({ widget: new GhostTextWidget(st.text), side: 1 }).range(st.pos),
      ]);
    }),
});

function acceptFull(view: EditorView): boolean {
  // 本地补全菜单处于打开态时优先把 Tab 交给补全菜单
  if (completionStatus(view.state) === "active") return false;
  const st = view.state.field(ghostField, false);
  if (!st || !st.text) return false;
  view.dispatch({
    changes: { from: st.pos, to: st.pos, insert: st.text },
    selection: { anchor: st.pos + st.text.length },
    effects: setGhost.of(null),
  });
  return true;
}

function acceptPartial(view: EditorView): boolean {
  const st = view.state.field(ghostField, false);
  if (!st || !st.text) return false;
  let chunk: string;
  const nl = st.text.indexOf("\n");
  if (nl > 0) {
    chunk = st.text.slice(0, nl);
  } else if (nl === 0) {
    const nextNl = st.text.indexOf("\n", 1);
    chunk = nextNl > 0 ? st.text.slice(0, nextNl) : st.text;
  } else {
    // 单行预测：按词/符号段渐进采纳（更贴近 IDEA / Copilot 手感）
    const wordM = /^(\s*[\p{L}\p{N}_$]+|\s*[^\s\p{L}\p{N}_$]+)/u.exec(st.text);
    chunk = wordM ? wordM[0] : st.text;
  }
  if (!chunk) return false;
  const rest = st.text.slice(chunk.length);
  view.dispatch({
    changes: { from: st.pos, to: st.pos, insert: chunk },
    selection: { anchor: st.pos + chunk.length },
    effects: setGhost.of(rest ? { pos: st.pos + chunk.length, text: rest } : null),
  });
  return true;
}

function dismissGhost(view: EditorView): boolean {
  if (completionStatus(view.state) === "active") return false;
  const st = view.state.field(ghostField, false);
  if (!st) return false;
  view.dispatch({ effects: setGhost.of(null) });
  return true;
}

function emitBusy(busy: boolean) {
  window.dispatchEvent(new CustomEvent("emd-predict-busy", { detail: busy }));
}

export interface CodePredictOpts {
  getPath: () => string;
  isEnabled: () => boolean;
}

export function createCodePredictExtension(opts: CodePredictOpts): Extension {
  let reqSeq = 0;

  async function requestNow(view: EditorView, manual = false) {
    if (!opts.isEnabled()) return;
    if (!manual && completionStatus(view.state) === "active") return;
    const path = opts.getPath();
    if (!path) return;
    const sel = view.state.selection.main;
    if (!sel.empty) return;
    const pos = sel.head;
    const doc = view.state.doc;
    if (doc.length < 4) return;
    const line = doc.lineAt(pos);
    // 光标所在行后方已有大量代码，或刚敲出空注释前缀（// / #）时跳过自动预测，减少误触发并节省 Token
    const beforeOnLine = line.text.slice(0, pos - line.from).trim();
    const afterOnLine = line.text.slice(pos - line.from);
    if (!manual && (afterOnLine.trim().length > 24 || /^(?:\/\/|#|\/\*+|\*|--)$/.test(beforeOnLine))) return;

    const prefStart = Math.max(0, pos - 3000);
    const suffEnd = Math.min(doc.length, pos + 1000);
    const prefix = doc.sliceString(prefStart, pos);
    const suffix = doc.sliceString(pos, suffEnd);
    if (!prefix.trim()) return;

    const seq = ++reqSeq;
    const ext = path.split(".").pop()?.toLowerCase() ?? "";
    emitBusy(true);
    try {
      const text = await api.aiCodePredict(path, prefix, suffix, ext);
      if (seq !== reqSeq) return;
      // 验证视图、光标与补全态均未冲突，且当前文件未切换
      if (!text || opts.getPath() !== path) return;
      if (!manual && completionStatus(view.state) === "active") return;
      const curSel = view.state.selection.main;
      if (!curSel.empty || curSel.head !== pos) return;
      view.dispatch({ effects: setGhost.of({ pos, text }) });
    } catch {
      /* 预测失败静默，绝不弹窗打扰编码 */
    } finally {
      if (seq === reqSeq) emitBusy(false);
    }
  }

  const plugin = ViewPlugin.fromClass(
    class {
      timer: ReturnType<typeof setTimeout> | null = null;
      cancelPending() {
        if (this.timer) {
          clearTimeout(this.timer);
          this.timer = null;
        }
        reqSeq++;
        emitBusy(false);
      }
      update(u: ViewUpdate) {
        if (!u.docChanged) {
          // 鼠标点击或方向键挪动光标时立刻取消待发预测，杜绝错位弹出
          if (u.selectionSet) this.cancelPending();
          return;
        }
        // 仅在人工键入（input.type）时触发，避免粘贴整段代码、撤销/重做或外部刷新时误触发
        const isUserType = u.transactions.some((tr) => tr.isUserEvent("input.type"));
        this.cancelPending();
        if (!isUserType || !opts.isEnabled()) return;
        const v = u.view;
        this.timer = setTimeout(() => {
          this.timer = null;
          void requestNow(v, false);
        }, 550);
      }
      destroy() {
        this.cancelPending();
      }
    },
  );

  return [
    ghostField,
    plugin,
    Prec.highest(
      keymap.of([
        { key: "Tab", run: acceptFull },
        { key: "Mod-ArrowRight", run: acceptPartial },
        { key: "Escape", run: dismissGhost },
        {
          key: "Alt-\\",
          run: (v) => {
            void requestNow(v, true);
            return true;
          },
        },
      ]),
    ),
  ];
}
