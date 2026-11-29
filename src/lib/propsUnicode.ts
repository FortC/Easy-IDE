import { RangeSetBuilder, type Extension } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, WidgetType, type DecorationSet, type ViewUpdate } from "@codemirror/view";

// .properties 文件 \uXXXX 视图层实时可读中文解码（仿 IDEA Transparent native-to-ascii，按需懒加载）
class UnicodeSeqWidget extends WidgetType {
  constructor(
    readonly decoded: string,
    readonly raw: string,
  ) {
    super();
  }
  eq(other: UnicodeSeqWidget): boolean {
    return this.decoded === other.decoded && this.raw === other.raw;
  }
  toDOM(): HTMLElement {
    const span = document.createElement("span");
    span.className = "cm-prop-unicode";
    span.textContent = this.decoded;
    span.title = this.raw;
    return span;
  }
}

const reUnicodeRun = /(?:\\u[0-9a-fA-F]{4})+/g;

function buildPropsUnicodeDeco(v: EditorView): DecorationSet {
  const b = new RangeSetBuilder<Decoration>();
  const sel = v.state.selection.main;
  for (const { from, to } of v.visibleRanges) {
    const slice = v.state.doc.sliceString(from, to);
    reUnicodeRun.lastIndex = 0;
    let m: RegExpExecArray | null;
    while ((m = reUnicodeRun.exec(slice))) {
      const start = from + m.index;
      const end = start + m[0].length;
      if (sel.from <= end && sel.to >= start) continue;
      const decoded = m[0].replace(/\\u([0-9a-fA-F]{4})/g, (_all, hex: string) =>
        String.fromCharCode(parseInt(hex, 16)),
      );
      b.add(start, end, Decoration.replace({ widget: new UnicodeSeqWidget(decoded, m[0]) }));
    }
  }
  return b.finish();
}

export const propsUnicodePlugin: Extension = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(v: EditorView) {
      this.decorations = buildPropsUnicodeDeco(v);
    }
    update(u: ViewUpdate) {
      if (u.docChanged || u.viewportChanged || u.selectionSet) {
        this.decorations = buildPropsUnicodeDeco(u.view);
      }
    }
  },
  { decorations: (inst) => inst.decorations },
);
