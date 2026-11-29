/**
 * 仿 IntelliJ IDEA 书签系统（F11 切换行书签 / Shift+F11 书签列表）
 * - 按工作区持久化在 localStorage（不污染仓库文件）
 * - 提供 CodeMirror 行号槽书签标记与行微高亮扩展（按需懒加载，零首屏占用）
 */
import { StateEffect, StateField, RangeSet, type Extension } from "@codemirror/state";
import { Decoration, EditorView, GutterMarker, gutter, type DecorationSet } from "@codemirror/view";
import { useVaultStore } from "../stores/vault";

export interface BookmarkItem {
  id: string;
  path: string;
  /** 1 基行号 */
  line: number;
  preview: string;
  note: string;
  createdAt: number;
}

function storageKey(): string {
  const root = useVaultStore().root;
  return root ? `easyide.bookmarks:${root}` : "";
}

export function loadBookmarks(): BookmarkItem[] {
  const key = storageKey();
  if (!key) return [];
  try {
    const raw = localStorage.getItem(key);
    const arr = raw ? JSON.parse(raw) : [];
    return Array.isArray(arr) ? arr : [];
  } catch {
    return [];
  }
}

function saveBookmarks(list: BookmarkItem[]) {
  const key = storageKey();
  if (!key) return;
  try {
    localStorage.setItem(key, JSON.stringify(list));
  } catch {
    /* ignore */
  }
  window.dispatchEvent(new CustomEvent("emd-bookmarks-changed", { detail: list.length }));
}

export function bookmarkCount(): number {
  return loadBookmarks().length;
}

export function bookmarksForFile(path: string): BookmarkItem[] {
  if (!path) return [];
  const norm = path.replace(/\\/g, "/");
  return loadBookmarks().filter((b) => b.path === norm);
}

/** 切换某文件某行的书签，返回 true=已添加 / false=已取消 */
export function toggleBookmark(path: string, line: number, preview = ""): boolean {
  if (!path || line < 1) return false;
  const norm = path.replace(/\\/g, "/");
  const list = loadBookmarks();
  const idx = list.findIndex((b) => b.path === norm && b.line === line);
  if (idx >= 0) {
    list.splice(idx, 1);
    saveBookmarks(list);
    return false;
  }
  list.unshift({
    id: `${norm}:${line}:${Date.now()}`,
    path: norm,
    line,
    preview: preview.trim().slice(0, 120),
    note: "",
    createdAt: Date.now(),
  });
  saveBookmarks(list);
  return true;
}

export function updateBookmarkNote(id: string, note: string) {
  const list = loadBookmarks();
  const item = list.find((b) => b.id === id);
  if (!item) return;
  item.note = note.trim();
  saveBookmarks(list);
}

export function removeBookmark(id: string) {
  const list = loadBookmarks().filter((b) => b.id !== id);
  saveBookmarks(list);
}

export function clearAllBookmarks() {
  saveBookmarks([]);
}

// ---------------- CodeMirror 行号槽书签标记与行高亮 ----------------

const setBookmarkLines = StateEffect.define<number[]>();

class BookmarkGutterMarker extends GutterMarker {
  toDOM() {
    const el = document.createElement("span");
    el.className = "cm-bm-mark";
    el.title = "书签行（F11 取消 · Shift+F11 管理全部书签）";
    el.textContent = "★";
    return el;
  }
}

const bmMarker = new BookmarkGutterMarker();
const bmLineDeco = Decoration.line({ class: "cm-bm-line" });

const bookmarkLineState = StateField.define<number[]>({
  create: () => [],
  update(lines, tr) {
    for (const e of tr.effects) if (e.is(setBookmarkLines)) return e.value;
    return lines;
  },
});

const bookmarkDecoField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(deco, tr) {
    for (const e of tr.effects) {
      if (e.is(setBookmarkLines)) {
        const ranges = e.value
          .filter((n) => n >= 1 && n <= tr.state.doc.lines)
          .sort((a, b) => a - b)
          .map((n) => bmLineDeco.range(tr.state.doc.line(n).from));
        return Decoration.set(ranges, true);
      }
    }
    return deco.map(tr.changes);
  },
  provide: (f) => EditorView.decorations.from(f),
});

const bookmarkTheme = EditorView.baseTheme({
  ".cm-bm-gutter": {
    width: "14px",
    minWidth: "14px",
    display: "flex",
    flexDirection: "column",
  },
  ".cm-bm-gutter .cm-gutterElement": {
    display: "flex",
    alignItems: "center",
    justifyContent: "center",
    padding: "0",
    cursor: "pointer",
  },
  ".cm-bm-mark": {
    color: "var(--interactive-accent)",
    fontSize: "11px",
    lineHeight: "1",
    userSelect: "none",
  },
  ".cm-bm-line": {
    backgroundColor: "color-mix(in srgb, var(--interactive-accent) 9%, transparent)",
  },
});

export function createBookmarkExtension(): Extension {
  return [
    bookmarkLineState,
    bookmarkDecoField,
    gutter({
      class: "cm-bm-gutter",
      markers: (v) => {
        const lines = v.state.field(bookmarkLineState);
        if (!lines.length) return RangeSet.empty;
        const list = lines
          .filter((n) => n >= 1 && n <= v.state.doc.lines)
          .sort((a, b) => a - b)
          .map((n) => bmMarker.range(v.state.doc.line(n).from));
        return RangeSet.of(list, true);
      },
      initialSpacer: () => bmMarker,
    }),
    bookmarkTheme,
  ];
}

export function syncEditorBookmarks(view: EditorView, path: string) {
  const lines = bookmarksForFile(path).map((b) => b.line);
  view.dispatch({ effects: setBookmarkLines.of(lines) });
}
