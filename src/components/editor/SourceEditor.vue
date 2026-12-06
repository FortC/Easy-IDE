<template>
  <div ref="wrapEl" class="se-wrap">
    <div ref="host" class="cm-host" :class="{ 'is-code': !isMd }" @contextmenu="onCodeContextMenu" />
    <!-- 选中文本时浮动的 AI 快捷动作条（单一入口：点击均导向右侧 AI 面板，不弹出独立对话窗） -->
    <div
      v-show="aiBtn.visible"
      class="se-ai-bar"
      :style="{ left: aiBtn.x + 'px', top: aiBtn.y + 'px' }"
      @mousedown.prevent
    >
      <template v-if="!isMd">
        <button class="se-ai-act" title="让 AI 解读选中代码逻辑与风险" @click="runSelAi('explain')">
          解读
        </button>
        <button class="se-ai-act" title="让 AI 给出重构与性能优化建议" @click="runSelAi('refactor')">
          重构
        </button>
        <button class="se-ai-act" title="让 AI 为选中代码补全清晰中文注释" @click="runSelAi('comment')">
          注释
        </button>
        <span class="se-ai-sep" />
      </template>
      <template v-else>
        <button class="se-ai-act" title="让 AI 润色优化选中文字" @click="runSelAi('polish')">
          润色
        </button>
        <span class="se-ai-sep" />
      </template>
      <button class="se-ai-act is-primary" :title="t('se.askAi')" @click="askAi">
        问 AI
      </button>
    </div>

    <!-- Alt/Ctrl+点击同名多命中时的定义选择器 -->
    <div
      v-if="pick.open"
      class="gd-pick"
      :style="{ left: pickPos.x + 'px', top: pickPos.y + 'px' }"
      @mousedown.stop
    >
      <div class="gd-pick-hd">
        <span class="gd-pick-word">{{ pick.word }}</span>
        <span class="gd-pick-path">{{ pick.list.length }} 处定义</span>
      </div>
      <button
        v-for="(it, i) in pick.list"
        :key="it.path + ':' + it.line + ':' + it.name"
        class="gd-pick-row"
        :class="{ 'is-active': i === pick.idx }"
        :title="it.path + ':' + it.line"
        @mousemove="pick.idx = i"
        @click="gotoTarget(it)"
      >
        <span class="gd-pick-kind">{{ kindTag(it.kind) }}</span>
        <span class="gd-pick-main">
          <span class="gd-pick-name">{{ it.name }}</span>
          <span v-if="it.container" class="gd-pick-ct">{{ it.container }}</span>
        </span>
        <span class="gd-pick-path">{{ it.path.split('/').slice(-2).join('/') }}:{{ it.line }}</span>
      </button>
    </div>

    <!-- 找不到定义时的瞬时提示（过渡复用 anim.css 的 emd-fade，不重复定义） -->
    <Transition name="emd-fade">
      <div v-if="flash.on" class="gd-flash">{{ flash.msg }}</div>
    </Transition>

    <!-- 仿 IDEA 代码编辑器右键上下文菜单（按需填充，替代原生浏览器菜单） -->
    <DropdownMenu
      :open="ctxMenu.open"
      :x="ctxMenu.x"
      :y="ctxMenu.y"
      :items="ctxMenu.items"
      @select="onCtxSelect"
      @close="ctxMenu.open = false"
    />
  </div>
</template>

<script setup lang="ts">
import { onMounted, onUnmounted, reactive, ref, watch, computed } from "vue";
import { EditorState, Compartment, StateEffect, StateField, type Extension } from "@codemirror/state";
import {
  EditorView,
  Decoration,
  type DecorationSet,
  keymap,
  lineNumbers,
  highlightActiveLine,
  highlightActiveLineGutter,
} from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentLess, indentMore } from "@codemirror/commands";
import {
  acceptCompletion,
  autocompletion,
  closeBrackets,
  closeBracketsKeymap,
  completionStatus,
  nextSnippetField,
  prevSnippetField,
  type CompletionContext,
} from "@codemirror/autocomplete";
import {
  syntaxHighlighting,
  defaultHighlightStyle,
  bracketMatching,
  foldGutter,
  foldKeymap,
  indentOnInput,
  indentUnit,
} from "@codemirror/language";
import { useEditorStore } from "../../stores/editor";
import { useAgentStore } from "../../stores/agent";
import { useSettingsStore } from "../../stores/settings";
import { useVaultStore } from "../../stores/vault";
import { useUiStore } from "../../stores/ui";
import DropdownMenu, { type DropItem } from "../common/DropdownMenu.vue";
import { codeLangOf, isMarkdown } from "../../lib/filetypes";
import { t, tf } from "../../i18n";
import type { GotoTarget } from "../../lib/gotoDef";
import type { SymbolHit } from "../../types";

const host = ref<HTMLElement>();
const wrapEl = ref<HTMLElement>();
const editor = useEditorStore();
const agentStore = useAgentStore();
const settings = useSettingsStore();
const vault = useVaultStore();
const uiStore = useUiStore();
let view: EditorView | null = null;
/** 选区同步函数的转发引用（makeState 的 updateListener 需要提前访问） */
let syncSelectionRef: (() => void) | null = null;
let syncing = false; // 区分"编辑器输入"与"外部写入"

/** 当前活动文档是否为 markdown（否则按代码文件渲染） */
const isMd = computed(() => isMarkdown(editor.activePath));

/** 语言扩展舱：代码文件的语言包按需异步加载后注入 */
const langComp = new Compartment();
/** 代码配色主题舱：按需懒加载 editorThemes，移出首屏主包 */
const themeComp = new Compartment();
/** .properties Unicode (\uXXXX → 可读中文) 视图层解码舱 */
const propsUnicodeComp = new Compartment();
/** Markdown 专属扩展舱（双向链接/标签高亮、智能续行、图片粘贴，按需懒加载） */
const mdExtComp = new Compartment();
/** 人工改代码时的 AI 行内预测舱（按需懒加载，零首屏占用） */
const predictComp = new Compartment();
/** IDEA 常用编辑器快捷键舱（按需懒加载，含查找/替换/复制行/删行/跳定义/查引用等） */
const ideaKeymapComp = new Compartment();
/** 行级 VCS 差异高亮与提交追溯槽（按需懒加载，零首屏占用） */
const vcsComp = new Compartment();
/** 行书签槽与书签行微高亮（按需懒加载，零首屏占用） */
const bmComp = new Compartment();
/** 软折行舱：md 恒开，代码文件按 editor.codeWordWrap 动态切换零重建 */
const wrapComp = new Compartment();
let blameEnabled = false;

/** 代码编辑器右键菜单状态 */
const ctxMenu = reactive<{
  open: boolean;
  x: number;
  y: number;
  items: DropItem[];
  pos: number;
  word: string;
  lineNo: number;
}>({ open: false, x: 0, y: 0, items: [], pos: 0, word: "", lineNo: 1 });

async function onCodeContextMenu(e: MouseEvent) {
  if (isMd.value || !view || !editor.activePath) return;
  e.preventDefault();
  closePick();
  const pos = view.posAtCoords({ x: e.clientX, y: e.clientY }) ?? view.state.selection.main.head;
  const line = view.state.doc.lineAt(Math.min(pos, view.state.doc.length));
  const word = wordAtPos(line.text, pos - line.from);
  const sel = view.state.selection.main;
  const [ctxMod, bmMod] = await Promise.all([
    import("../../lib/editorContextMenu"),
    import("../../lib/bookmarks"),
  ]);
  const isBookmarked = bmMod
    .bookmarksForFile(editor.activePath)
    .some((b) => b.line === line.number);
  ctxMenu.pos = pos;
  ctxMenu.word = word;
  ctxMenu.lineNo = line.number;
  ctxMenu.x = e.clientX;
  ctxMenu.y = e.clientY;
  ctxMenu.items = ctxMod.buildEditorContextItems({
    path: editor.activePath,
    lineNo: line.number,
    word,
    hasSelection: !sel.empty,
    hasVcs: vault.vcsKind !== "none",
    isBookmarked,
  });
  ctxMenu.open = true;
}

async function onCtxSelect(key: string) {
  ctxMenu.open = false;
  if (!view) return;
  const v = view;
  const { execEditorContextAction } = await import("../../lib/editorContextMenu");
  await execEditorContextAction(
    key,
    v,
    {
      path: editor.activePath,
      lineNo: ctxMenu.lineNo,
      word: ctxMenu.word,
      hasSelection: !v.state.selection.main.empty,
      hasVcs: vault.vcsKind !== "none",
      isBookmarked: false,
    },
    {
      gotoDef: () => {
        if (ctxMenu.word) void doGoto(ctxMenu.word, ctxMenu.pos, v);
      },
      findUsages: () => {
        if (ctxMenu.word) {
          uiStore.rightVisible = true;
          uiStore.setRightTab("refs");
          setTimeout(() => {
            window.dispatchEvent(new CustomEvent("emd-find-usages", { detail: ctxMenu.word }));
          }, 60);
        } else {
          findUsagesAtCursor(v);
        }
      },
      reformat: () => {
        void import("../../lib/ideaKeymap").then((m) => m.reformatIndent(v));
      },
    },
  );
}

/** 绑定当前 EditorView 实例对应的文件路径与延迟同步计时器（切标签/保存/卸载前 0ms 强制刷写） */
let boundDocPath = "";
let docSyncTimer: ReturnType<typeof setTimeout> | null = null;
let docPendingFlush = false;

function flushDocNow() {
  if (docSyncTimer) {
    clearTimeout(docSyncTimer);
    docSyncTimer = null;
  }
  if (!docPendingFlush || !view || !boundDocPath) return;
  docPendingFlush = false;
  syncing = true;
  editor.setContent(view.state.doc.toString(), boundDocPath);
  syncing = false;
}

function scheduleDocSync() {
  const target = boundDocPath || editor.activePath;
  if (!target) return;
  docPendingFlush = true;
  editor.markLiveDirty(target);
  if (docSyncTimer) clearTimeout(docSyncTimer);
  const delay = isMd.value && editor.mode !== "source" ? 100 : 200;
  docSyncTimer = setTimeout(() => {
    docSyncTimer = null;
    flushDocNow();
  }, delay);
}

// ---- .properties 文件 \uXXXX 视图层实时可读中文解码（按需懒加载，减轻首屏包体） ----
let propsUnicodeReq = 0;
function syncPropsUnicode() {
  const token = ++propsUnicodeReq;
  const need = /\.properties$/i.test(editor.activePath) && editor.decodePropsUnicode;
  if (!need) {
    view?.dispatch({ effects: propsUnicodeComp.reconfigure([]) });
    return;
  }
  void import("../../lib/propsUnicode").then((m) => {
    if (token !== propsUnicodeReq || !view) return;
    if (/\.properties$/i.test(editor.activePath) && editor.decodePropsUnicode) {
      view.dispatch({ effects: propsUnicodeComp.reconfigure([m.propsUnicodePlugin]) });
    }
  });
}

let mdExtReq = 0;
function syncMdExtensions() {
  const token = ++mdExtReq;
  if (!isMd.value) {
    view?.dispatch({ effects: mdExtComp.reconfigure([]) });
    return;
  }
  void import("../../lib/markdown/mdEditorExt").then((m) => {
    if (token !== mdExtReq || !view || !isMd.value) return;
    view.dispatch({ effects: mdExtComp.reconfigure(m.createMdEditorExtensions()) });
  });
}

// ---------- 选中浮动 AI 按钮与光标状态（rAF 合并，避免每次按键触发同步 layout reflow） ----------
const aiBtn = reactive({ visible: false, x: 0, y: 0, text: "" });
let selRaf = 0;

function scheduleSelectionSync() {
  if (selRaf) return;
  selRaf = requestAnimationFrame(() => {
    selRaf = 0;
    const v = view;
    if (v) {
      const sel = v.state.selection.main;
      const line = v.state.doc.lineAt(sel.head);
      editor.setCursor(line.number, sel.head - line.from + 1, sel.empty ? 0 : Math.abs(sel.to - sel.from));
    }
    syncSelectionRef?.();
    updateAiButton();
  });
}

function updateAiButton() {
  const v = view;
  if (!v || !wrapEl.value) return;
  const sel = v.state.selection.main;
  const text = v.state.sliceDoc(sel.from, sel.to);
  if (sel.empty || !text.trim()) {
    aiBtn.visible = false;
    return;
  }
  aiBtn.text = text;
  const coords = v.coordsAtPos(sel.head);
  const rect = wrapEl.value.getBoundingClientRect();
  if (!coords) {
    aiBtn.visible = false;
    return;
  }
  const barW = isMd.value ? 120 : 216;
  aiBtn.x = Math.min(Math.max(coords.left - rect.left, 8), Math.max(8, (rect.width || 400) - barW));
  aiBtn.y = Math.max(coords.top - rect.top - 34, 6);
  aiBtn.visible = true;
}

function askAi() {
  aiBtn.visible = false;
  // 导向 AI 面板；选区上下文已由 syncSelection 挂载，直接问即可
  agentStore.openPanel();
  setTimeout(() => window.dispatchEvent(new CustomEvent("emd-focus-ai-input")), 60);
}

function runSelAi(kind: "explain" | "refactor" | "comment" | "polish") {
  aiBtn.visible = false;
  const prompts: Record<typeof kind, string> = {
    explain: "请简明解读选中的这段代码逻辑、关键依赖与潜在风险。",
    refactor: "请审查选中的这段代码，指出可读性、健壮性或性能问题，并给出可直接应用的重构版本。",
    comment: "请为选中的这段代码补充清晰、简洁的中文文档注释与关键逻辑注释，不要改动原有业务逻辑。",
    polish: "请润色选中的这段文字，使其更精炼清晰，保留原意并直接给出改写结果。",
  };
  agentStore.openPanel();
  void agentStore.run(prompts[kind]);
}

// ---------- 格式动作（按需懒加载 mdFormat.ts，移出首屏 JS） ----------
function runAction(key: string) {
  const v = view;
  if (!v) return;
  void import("../../lib/markdown/mdFormat").then((m) => {
    if (view === v) m.runMdFormatAction(v, key);
  });
}

function onFormatEvent(e: Event) {
  runAction((e as CustomEvent<string>).detail);
}

function onInsertText(e: Event) {
  const v = view;
  if (!v) return;
  const text = (e as CustomEvent<string>).detail;
  const sel = v.state.selection.main;
  v.dispatch({
    changes: { from: sel.from, to: sel.to, insert: text },
    selection: { anchor: sel.from + text.length },
    effects: EditorView.scrollIntoView(sel.from + text.length),
  });
  v.focus();
}

/** AI 结果替换当前选区 */
function onReplaceSelection(e: Event) {
  const v = view;
  if (!v) return;
  const text = (e as CustomEvent<string>).detail;
  const sel = v.state.selection.main;
  const from = sel.empty ? sel.from : sel.from;
  const to = sel.empty ? sel.from : sel.to;
  v.dispatch({
    changes: { from, to, insert: text },
    selection: { anchor: from + text.length },
    effects: EditorView.scrollIntoView(from + text.length),
  });
  v.focus();
}

// ---- B7-A 档：本地智能联想（多语言关键字/标准库/注解/点号成员/模板 + 当前缓冲 + 工作区符号，按需懒加载） ----
let symbolCompletionSeq = 0;
function smartCompletion(ctx: CompletionContext) {
  if (insideStringOrComment(ctx)) return null;
  const seq = ++symbolCompletionSeq;
  const path = editor.activePath;
  return import("../../lib/localSuggest").then((m) =>
    m.buildSmartCompletions(ctx, path, () => seq !== symbolCompletionSeq),
  );
}

/** 根据文件内容与扩展名自动识别缩进风格（Tab / 2 空格 / 4 空格） */
function detectIndent(doc: string, path: string): { unit: string; size: number; label: string } {
  let tabs = 0;
  let sp2 = 0;
  let sp4 = 0;
  const lines = doc.split("\n", 140);
  for (const ln of lines) {
    if (!ln.trim()) continue;
    if (ln[0] === "\t") {
      tabs++;
    } else if (ln[0] === " ") {
      let n = 0;
      while (n < ln.length && ln[n] === " ") n++;
      if (n === 2) sp2++;
      else if (n >= 4 && n % 4 === 0) sp4++;
      else if (n >= 2 && n % 2 === 0) sp2++;
    }
  }
  if (tabs > sp2 + sp4 && tabs >= 2) return { unit: "\t", size: 4, label: "Tab" };
  if (sp4 > sp2 && sp4 >= 2) return { unit: "    ", size: 4, label: "4 空格" };
  if (sp2 > sp4 && sp2 >= 2) return { unit: "  ", size: 2, label: "2 空格" };
  const ext = path.split(".").pop()?.toLowerCase() ?? "";
  if (["java", "kt", "groovy", "py", "cs", "rs", "go", "c", "h", "cpp", "hpp", "php", "sql"].includes(ext)) {
    return { unit: "    ", size: 4, label: "4 空格" };
  }
  return { unit: "  ", size: 2, label: "2 空格" };
}

/** 编码区 Tab：优先补全/代码模板跳转，其余始终插入缩进（多行选中整块缩进），绝不让焦点跑出编辑器 */
function handleSmartTab(v: EditorView): boolean {
  if (completionStatus(v.state) === "active") {
    return acceptCompletion(v) || true;
  }
  if (nextSnippetField(v)) return true;
  const { state } = v;
  const sel = state.selection.main;
  if (!sel.empty) {
    const lFrom = state.doc.lineAt(sel.from);
    const lTo = state.doc.lineAt(sel.to);
    const firstNonWs = lFrom.from + (lFrom.text.length - lFrom.text.trimStart().length);
    if (lTo.number > lFrom.number || sel.from <= firstNonWs) {
      indentMore(v);
      return true;
    }
  }
  const unit = state.facet(indentUnit) || "  ";
  // 行首空白内按 Tab 自动对齐到下一个制表位（贴合 IDEA / VSCode 手感），空行也稳定生效
  if (sel.empty && unit !== "\t") {
    const line = state.doc.lineAt(sel.head);
    const before = line.text.slice(0, sel.head - line.from);
    if (/^ *$/.test(before)) {
      const rem = unit.length - (before.length % unit.length);
      const pad = " ".repeat(rem || unit.length);
      v.dispatch({
        changes: { from: sel.head, to: sel.head, insert: pad },
        selection: { anchor: sel.head + pad.length },
        userEvent: "input.indent",
      });
      return true;
    }
  }
  v.dispatch(state.replaceSelection(unit));
  return true;
}

/** 编码区 Shift+Tab：优先回退代码模板占位符，其余减少当前/选中行缩进，绝不失焦 */
function handleSmartShiftTab(v: EditorView): boolean {
  if (prevSnippetField(v)) return true;
  indentLess(v);
  return true;
}

/** 粗判光标是否位于字符串/注释内：语言包未就绪时也保守跳过，宁可少联想不可错联想 */
function insideStringOrComment(ctx: CompletionContext): boolean {
  const line = ctx.state.doc.lineAt(ctx.pos);
  const text = line.text.slice(0, ctx.pos - line.from);
  // 忽略转义引号，避免 \" 误判
  const clean = text.replace(/\\["']/g, "");
  const dq = (clean.match(/"/g) || []).length;
  const sq = (clean.match(/'/g) || []).length;
  if (dq % 2 === 1 || sq % 2 === 1) return true;
  if (/^\s*(\/\/|#|\/\*|\*\s)/.test(text)) return true;
  return /\/\*/.test(text) && !/\*\//.test(text);
}

// ---- Alt/Ctrl+点击跳定义（仿 IDEA） ----
/** 同名多命中时的选择器；单命中直接跳，不打扰用户 */
const pick = reactive<{ open: boolean; word: string; list: GotoTarget[]; idx: number }>({
  open: false,
  word: "",
  list: [],
  idx: 0,
});
/** Alt/Ctrl 按下时高亮光标下的标识符，给出「可跳转」的视觉暗示 */
const altHint = reactive<{ on: boolean; from: number; to: number }>({
  on: false,
  from: 0,
  to: 0,
});
/** 正在解析中：避免连点打爆后端 */
let defBusy = false;

function isJumpMod(e: MouseEvent): boolean {
  return (e.altKey || (e.ctrlKey && !e.shiftKey)) && !e.metaKey;
}

function clearAltHint(v?: EditorView | null) {
  if (!altHint.on) return;
  altHint.on = false;
  (v ?? view)?.dispatch({ effects: hintEffect(null) });
}

function closePick() {
  pick.open = false;
  pick.list = [];
  pick.word = "";
  pick.idx = 0;
}

/** 跳到目标位置；跳转前写入导航历史以便 Alt+← 返回 */
function gotoTarget(tg: GotoTarget) {
  const cur = editor.activePath;
  if (cur) {
    void import("../../lib/gotoDef").then((m) => m.recordNavLocation(cur, editor.cursorLine));
  }
  closePick();
  if (tg.path === cur) {
    gotoLine(Math.max(0, tg.line - 1), true);
    return;
  }
  editor.pendingJump = { line: Math.max(0, tg.line - 1) };
  void editor.openNote(tg.path);
}

function wordAtPos(lineText: string, relPos: number): string {
  const isIdent = (ch: string) => /[\p{L}\p{N}_$]/u.test(ch);
  let p = Math.min(relPos, Math.max(0, lineText.length - 1));
  if (!isIdent(lineText[p] ?? "") && p > 0 && isIdent(lineText[p - 1] ?? "")) p -= 1;
  if (!isIdent(lineText[p] ?? "")) return "";
  let l = p;
  while (l > 0 && isIdent(lineText[l - 1])) l -= 1;
  let r = p + 1;
  while (r < lineText.length && isIdent(lineText[r])) r += 1;
  return lineText.slice(l, r);
}

async function doGoto(word: string, anchor?: number, activeView?: EditorView) {
  if (defBusy || !word) return;
  defBusy = true;
  try {
    const v = activeView ?? view;
    const pos = anchor ?? v?.state.selection.main.head ?? 0;
    const line = v ? v.state.doc.lineAt(Math.min(pos, v.state.doc.length)) : null;
    const { resolveDefinition } = await import("../../lib/gotoDef");
    const list = await resolveDefinition(
      word,
      editor.activePath,
      v && line
        ? {
            docText: v.state.doc.toString(),
            lineText: line.text,
            lineNo: line.number,
            col: pos - line.from,
          }
        : undefined,
    );
    if (!list.length) {
      flashHint(`${t("gd.notFound")}：${word}`);
      return;
    }
    if (list.length === 1) gotoTarget(list[0]);
    else {
      pick.word = word;
      pick.list = list;
      pick.idx = 0;
      pick.open = true;
      if (v) {
        const c = v.coordsAtPos(Math.min(pos, v.state.doc.length));
        if (c) placePick(c.left, c.bottom);
        else placePick(0, 0);
      }
    }
  } finally {
    defBusy = false;
  }
}

/** 顶部瞬时提示（找不到定义时用，2200ms 自动消失） */
const flash = reactive({ msg: "", on: false });
let flashTimer: number | undefined;
function flashHint(msg: string) {
  flash.msg = msg;
  flash.on = true;
  if (flashTimer) window.clearTimeout(flashTimer);
  flashTimer = window.setTimeout(() => (flash.on = false), 2200);
}

function kindTag(kind: string): string {
  return (
    {
      class: "C",
      interface: "I",
      enum: "E",
      record: "R",
      method: "M",
      function: "F",
      field: "A",
      variable: "V",
      param: "P",
      file: "#",
    }[kind] ?? "?"
  );
}

/** 选择器定位：跟随光标位置，夹在编辑器可视区内 */
const pickPos = reactive({ x: 0, y: 0 });
function placePick(clientX: number, clientY: number) {
  const wrap = wrapEl.value;
  if (!wrap) return;
  const r = wrap.getBoundingClientRect();
  const w = 320;
  const h = Math.min(pick.list.length * 26 + 34, 300);
  pickPos.x = Math.min(Math.max(8, clientX - r.left), Math.max(8, r.width - w - 8));
  pickPos.y = Math.min(Math.max(8, clientY - r.top + 18), Math.max(8, r.height - h - 8));
}

/** Alt/Ctrl 悬停命中 rAF 节流（避免高回报率鼠标每毫秒触发 posAtCoords 布局测量） */
let hoverRaf = 0;
let hoverLastEvent: MouseEvent | null = null;

/**
 * Alt/Ctrl+点击：取光标处标识符或 import 路径并跳转。
 * 只在代码语境生效（md 下无符号索引，故不启用）。
 */
const gotoDefHandler = EditorView.domEventHandlers({
  mousedown(event, v) {
    if (isMd.value) return false;
    if (!isJumpMod(event) || event.button !== 0) {
      if (pick.open) closePick();
      return false;
    }
    const pos = v.posAtCoords({ x: event.clientX, y: event.clientY });
    if (pos === null || pos === undefined) return false;
    const line = v.state.doc.lineAt(pos);
    const word = wordAtPos(line.text, pos - line.from);
    if (!word) return false;
    event.preventDefault();
    event.stopPropagation();
    clearAltHint(v);
    closePick();
    void doGoto(word, pos, v);
    return true;
  },
  mousemove(event, v) {
    if (isMd.value) return false;
    if (!isJumpMod(event)) {
      if (hoverRaf) {
        cancelAnimationFrame(hoverRaf);
        hoverRaf = 0;
      }
      hoverLastEvent = null;
      clearAltHint(v);
      return false;
    }
    hoverLastEvent = event;
    if (hoverRaf) return false;
    hoverRaf = requestAnimationFrame(() => {
      hoverRaf = 0;
      const ev = hoverLastEvent;
      hoverLastEvent = null;
      if (!ev || !view || view !== v || !isJumpMod(ev)) {
        clearAltHint(v);
        return;
      }
      const pos = v.posAtCoords({ x: ev.clientX, y: ev.clientY });
      if (pos === null || pos === undefined) {
        clearAltHint(v);
        return;
      }
      const line = v.state.doc.lineAt(pos);
      const relPos = pos - line.from;
      const word = wordAtPos(line.text, relPos);
      if (!word) {
        clearAltHint(v);
        return;
      }
      const isIdent = (ch: string) => /[\p{L}\p{N}_$]/u.test(ch);
      let p = Math.min(relPos, Math.max(0, line.text.length - 1));
      if (!isIdent(line.text[p] ?? "") && p > 0 && isIdent(line.text[p - 1] ?? "")) p -= 1;
      while (p > 0 && isIdent(line.text[p - 1])) p -= 1;
      const from = line.from + p;
      const to = from + word.length;
      if (altHint.on && altHint.from === from && altHint.to === to) return;
      altHint.on = true;
      altHint.from = from;
      altHint.to = to;
      v.dispatch({ effects: hintEffect(Decoration.set(hintMark.range(from, to))) });
    });
    return false;
  },
  mouseleave(_event, v) {
    if (hoverRaf) {
      cancelAnimationFrame(hoverRaf);
      hoverRaf = 0;
    }
    hoverLastEvent = null;
    clearAltHint(v);
    return false;
  },
});

/** Alt 悬停高亮：用 StateEffect 驱动，避免重建 editor */
const setHint = StateEffect.define<DecorationSet>();
const hintMark = Decoration.mark({ class: "cm-goto-def-hint" });
const hintState = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(deco, tr) {
    for (const e of tr.effects) if (e.is(setHint)) return e.value;
    // 文档变化后旧区间失效，必须跟随映射，否则高亮会漂移到别处
    return deco.map(tr.changes);
  },
  provide: (f) => EditorView.decorations.from(f),
});
const hintEffect = (v: DecorationSet | null) => setHint.of(v ?? Decoration.none);

function makeState(): EditorState {
  boundDocPath = editor.activePath;
  const md = isMd.value;
  const indent = detectIndent(editor.content, editor.activePath);
  editor.indentLabel = indent.label;
  const exts: Extension[] = [
    history(),
    EditorState.tabSize.of(indent.size),
    indentUnit.of(indent.unit),
    keymap.of([
      { key: "Tab", run: handleSmartTab, preventDefault: true },
      { key: "Shift-Tab", run: handleSmartShiftTab, preventDefault: true },
      ...(md
        ? [
            // Ctrl+B 加粗 / Ctrl+I 斜体（仅 md 生效；代码模式下 Ctrl+I 唤起 AI 面板）
            { key: "Mod-b", run: () => (view ? (runAction("bold"), true) : false) },
            { key: "Mod-i", run: () => (view ? (runAction("italic"), true) : false) },
          ]
        : [
            {
              key: "Mod-i",
              run: () => {
                agentStore.openPanel();
                setTimeout(() => window.dispatchEvent(new CustomEvent("emd-focus-ai-input")), 60);
                return true;
              },
            },
            ...closeBracketsKeymap,
          ]),
      ...defaultKeymap,
      ...historyKeymap,
    ]),
    // md 保持默认高亮 + UI 令牌；代码文件按需注入 editorThemes 语法高亮与配色变量
    themeComp.of(md ? [syntaxHighlighting(defaultHighlightStyle)] : []),
    langComp.of([]),
    propsUnicodeComp.of([]),
    mdExtComp.of([]),
    predictComp.of([]),
    ideaKeymapComp.of([]),
    vcsComp.of([]),
    bmComp.of([]),
    wrapComp.of(md || editor.codeWordWrap ? [EditorView.lineWrapping] : []),
    EditorView.updateListener.of((u) => {
      if (u.docChanged && !syncing) {
        scheduleDocSync();
      }
      if (u.selectionSet || u.docChanged) {
        scheduleSelectionSync();
      }
    }),
  ];
  if (!md) {
    // 代码文件：行号 + 折叠 + 括号匹配 + 自动补括号 + 活动行号高亮；折行由 wrapComp 控制
    exts.push(
      lineNumbers(),
      foldGutter(),
      indentOnInput(),
      bracketMatching(),
      closeBrackets(),
      highlightActiveLine(),
      highlightActiveLineGutter(),
      // Alt+点击跳定义 + Alt 悬停高亮（仅代码语境，md 无符号索引）
      hintState,
      gotoDefHandler,
      // B7-A 档：语言语法/标准库/注解/成员/模板 + 工作区符号融合联想（不 override，保留语言包自带补全）
      EditorState.languageData.of(() => [{ autocomplete: smartCompletion }]),
      autocompletion({
        activateOnTyping: true,
        maxRenderedOptions: 32,
        icons: true,
      }),
      keymap.of([...foldKeymap]),
    );
  }
  exts.push(
    EditorView.theme({
      "&": {
        height: "100%",
        fontSize: md ? "var(--font-text-size)" : "calc(14px * var(--font-scale))",
      },
      ".cm-scroller": {
        fontFamily: md ? "var(--font-text)" : "var(--font-mono)",
        lineHeight: md ? "1.6" : "1.55",
        padding: md ? "12px 8px" : "8px 0",
      },
      ".cm-content": { caretColor: "var(--interactive-accent)" },
      "&.cm-focused": { outline: "none" },
    }),
  );
  return EditorState.create({ doc: editor.content, extensions: exts });
}

/** IDEA Ctrl+B / F4 / F12：跳转到光标下标识符的定义 */
function gotoDefAtCursor(v: EditorView): boolean {
  if (isMd.value) return false;
  const pos = v.state.selection.main.head;
  const line = v.state.doc.lineAt(pos);
  const word = wordAtPos(line.text, pos - line.from);
  if (!word) return false;
  closePick();
  void doGoto(word, pos, v);
  return true;
}

/** IDEA Alt+F7：打开右侧引用面板并查找光标下符号的跨文件引用 */
function findUsagesAtCursor(v: EditorView): boolean {
  if (isMd.value) return false;
  const pos = v.state.selection.main.head;
  const line = v.state.doc.lineAt(pos);
  const word = wordAtPos(line.text, pos - line.from);
  uiStore.rightVisible = true;
  uiStore.setRightTab("refs");
  if (word) {
    setTimeout(() => {
      window.dispatchEvent(new CustomEvent("emd-find-usages", { detail: word }));
    }, 60);
  }
  return true;
}

/** 语言包（含 Markdown 与各代码语言）按需异步加载，就绪后注入语言舱；序列号防快速切标签串包 */
let langSeq = 0;
function loadLanguage() {
  const path = editor.activePath;
  const seq = ++langSeq;
  if (!path) {
    view?.dispatch({ effects: [langComp.reconfigure([]), ideaKeymapComp.reconfigure([])] });
    return;
  }
  const md = isMarkdown(path);
  // 懒加载 IDEA 编辑器快捷键（查找/替换/复制行/删行/跳定义/查引用等，零首屏占用）
  import("../../lib/ideaKeymap")
    .then((m) => {
      if (seq !== langSeq || !view) return;
      const ext = m.createIdeaKeymapExtension({
        isMd: md,
        getPath: () => editor.activePath,
        onGotoDef: gotoDefAtCursor,
        onFindUsages: findUsagesAtCursor,
        onNavBack: () => (window.dispatchEvent(new CustomEvent("emd-nav-go", { detail: "back" })), true),
        onNavForward: () => (window.dispatchEvent(new CustomEvent("emd-nav-go", { detail: "fwd" })), true),
      });
      view.dispatch({ effects: ideaKeymapComp.reconfigure([ext]) });
    })
    .catch(() => {
      /* 忽略 */
    });
  // 懒加载行级 VCS 修改背景标记与提交追溯槽、以及书签槽（仅代码文件，零首屏占用）
  if (!md) {
    import("../../lib/editorVcs")
      .then((m) => {
        if (seq !== langSeq || !view || isMarkdown(editor.activePath)) return;
        view.dispatch({ effects: vcsComp.reconfigure([m.createVcsEditorExtension(() => editor.activePath)]) });
        void m.refreshVcsLineChanges(view, editor.activePath);
        if (blameEnabled) void m.setEditorBlameVisible(view, editor.activePath, true);
      })
      .catch(() => {
        /* 忽略 */
      });
    import("../../lib/bookmarks")
      .then((m) => {
        if (seq !== langSeq || !view || isMarkdown(editor.activePath)) return;
        view.dispatch({ effects: bmComp.reconfigure([m.createBookmarkExtension()]) });
        m.syncEditorBookmarks(view, editor.activePath);
      })
      .catch(() => {
        /* 忽略 */
      });
  } else {
    view?.dispatch({ effects: [vcsComp.reconfigure([]), bmComp.reconfigure([])] });
  }
  if (md) {
    view?.dispatch({ effects: predictComp.reconfigure([]) });
    import("@codemirror/lang-markdown")
      .then((m) => {
        if (seq === langSeq) view?.dispatch({ effects: langComp.reconfigure([m.markdown()]) });
      })
      .catch(() => {
        /* 语言包加载失败则保持基础编辑 */
      });
    return;
  }
  // 代码文件按需挂载 AI 行内代码预测（懒加载，零首屏占用）
  import("../../lib/codePredict")
    .then((m) => {
      if (seq !== langSeq || !view || isMarkdown(editor.activePath)) return;
      const ext = m.createCodePredictExtension({
        getPath: () => editor.activePath,
        isEnabled: () =>
          settings.data.ai_code_predict &&
          (settings.data.local_llm_enabled || !!settings.data.ai_api_key.trim()),
      });
      view.dispatch({ effects: predictComp.reconfigure([ext]) });
    })
    .catch(() => {
      /* 忽略 */
    });
  const spec = codeLangOf(path);
  if (!spec) {
    view?.dispatch({ effects: langComp.reconfigure([]) });
    return;
  }
  spec
    .load()
    .then((exts) => {
      if (seq === langSeq) view?.dispatch({ effects: langComp.reconfigure(exts) });
    })
    .catch(() => {
      /* 语言包加载失败则保持纯文本编辑 */
    });
}

/**
 * 同步代码配色主题变量与高亮扩展（按需懒加载 editorThemes，零首屏占用）。
 * 换肤只需重设变量（零重建）；md 模式清除变量，回落 UI 令牌。
 */
let themeSeq = 0;
function syncThemeVars() {
  const el = host.value;
  if (!el) return;
  const seq = ++themeSeq;
  const md = isMd.value;
  void import("../../lib/editorThemes").then((m) => {
    if (seq !== themeSeq || !host.value) return;
    if (md) {
      m.applyCodeThemeVars(host.value, null);
      view?.dispatch({ effects: themeComp.reconfigure([syntaxHighlighting(defaultHighlightStyle)]) });
      return;
    }
    m.applyCodeThemeVars(host.value, m.resolveCodeTheme(settings.data.code_theme, settings.data.theme));
    view?.dispatch({ effects: themeComp.reconfigure(m.codeThemeExtensions()) });
  });
}

/** 定位到某行（0 基）及可选列（1 基）并滚动到可视区 */
function gotoLine(line: number, center = false, col?: number) {
  if (!view) return;
  const l = view.state.doc.line(Math.min(Math.max(1, line + 1), view.state.doc.lines));
  const offset = col && col > 1 ? Math.min(col - 1, l.length) : 0;
  const pos = l.from + offset;
  view.dispatch({
    selection: { anchor: pos },
    effects: EditorView.scrollIntoView(pos, { y: center ? "center" : "start" }),
  });
  view.focus();
}

onMounted(() => {
  if (!host.value) return;
  syncThemeVars();
  view = new EditorView({ parent: host.value, state: makeState() });

  // AI5 选区上下文：选中代码即挂载到 agent store，
  // Ctrl+I 唤起 AI 面板即可直接提问，无需复制粘贴
  const syncSelection = () => {
    const v = view;
    if (!v) return;
    const sel = v.state.selection.main;
    const path = editor.activePath;
    if (sel.empty || !path) {
      if (agentStore.contextSelection !== null) agentStore.setSelectionContext(null);
      return;
    }
    const text = v.state.sliceDoc(sel.from, sel.to);
    if (!text.trim()) {
      agentStore.setSelectionContext(null);
      return;
    }
    const lineFrom = v.state.doc.lineAt(sel.from);
    const lineTo = v.state.doc.lineAt(sel.to);
    agentStore.setSelectionContext({
      name: path.split("/").pop() ?? path,
      path,
      text,
      from: lineFrom.number - 1,
      to: lineTo.number - 1,
    });
  };

  // Ctrl+I 唤起 AI 面板（选中代码已自动挂载为上下文）。
  // 注意：md 模式下 Ctrl+i 已被斜体占用，故仅代码模式生效。
  const onAskAi = (e: KeyboardEvent) => {
    if (!(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== "i") return;
    if (!view || !view.hasFocus || isMd.value) return;
    e.preventDefault();
    agentStore.openPanel();
    setTimeout(() => window.dispatchEvent(new CustomEvent("emd-focus-ai-input")), 60);
  };
  window.addEventListener("keydown", onAskAi);
  // Alt/Ctrl+点击后的消歧：↑↓ 移动、Enter 确认、Esc 关闭、数字键直选（≤9 项）
  const onPickKey = (e: KeyboardEvent) => {
    if (!pick.open) return;
    if (e.key === "Escape") {
      e.preventDefault();
      closePick();
      return;
    }
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = pick.list.length;
      if (n) pick.idx = (pick.idx + (e.key === "ArrowDown" ? 1 : -1) + n) % n;
      return;
    }
    if (e.key === "Enter") {
      const it = pick.list[pick.idx];
      if (it) {
        e.preventDefault();
        gotoTarget(it);
      }
      return;
    }
    if (/^[1-9]$/.test(e.key)) {
      const it = pick.list[Number(e.key) - 1];
      if (it) {
        e.preventDefault();
        gotoTarget(it);
      }
    }
  };
  const onModKeyUp = (e: KeyboardEvent) => {
    if (e.key === "Alt" || e.key === "Control") clearAltHint();
  };
  const onWinBlur = () => clearAltHint();
  window.addEventListener("keydown", onPickKey);
  window.addEventListener("keyup", onModKeyUp);
  window.addEventListener("blur", onWinBlur);
  onUnmounted(() => {
    window.removeEventListener("keydown", onAskAi);
    window.removeEventListener("keydown", onPickKey);
    window.removeEventListener("keyup", onModKeyUp);
    window.removeEventListener("blur", onWinBlur);
  });

  syncSelectionRef = syncSelection;
  editor.registerLiveFlush(flushDocNow);
  // 初始化时同步一次（可能已有选区）
  syncSelection();
  // 首开文件即刻按需加载语言包与消费待跳转行（修复首次打开代码文件无语法高亮与行跳转失效）
  loadLanguage();
  syncPropsUnicode();
  syncMdExtensions();
  if (editor.pendingJump?.line !== undefined) {
    const jump = editor.pendingJump;
    editor.pendingJump = jump.anchor ? { anchor: jump.anchor } : null;
    gotoLine(jump.line!, true);
  }

  // 容器尺寸变化（拖窗口/拖分屏分隔条）后强制重新测量，避免留白
  const ro = new ResizeObserver(() => view?.requestMeasure());
  ro.observe(host.value);
  onUnmounted(() => ro.disconnect());

  // 分屏模式双向滚动同步（rAF 节流 + 防互锁）
  let edScrollLockUntil = 0;
  let edScrollRaf = 0;
  const scroller = view.scrollDOM;
  const onEdScroll = () => {
    if (!isMd.value || editor.mode !== "split") return;
    if (performance.now() < edScrollLockUntil || edScrollRaf) return;
    edScrollRaf = requestAnimationFrame(() => {
      edScrollRaf = 0;
      const max = scroller.scrollHeight - scroller.clientHeight;
      if (max <= 0) return;
      window.dispatchEvent(new CustomEvent("emd-editor-scroll", { detail: scroller.scrollTop / max }));
    });
  };
  const onPreviewScroll = (ev: Event) => {
    if (!isMd.value || editor.mode !== "split") return;
    const ratio = (ev as CustomEvent<number>).detail;
    if (typeof ratio !== "number" || Number.isNaN(ratio)) return;
    const max = scroller.scrollHeight - scroller.clientHeight;
    if (max <= 0) return;
    edScrollLockUntil = performance.now() + 120;
    scroller.scrollTop = ratio * max;
  };
  scroller.addEventListener("scroll", onEdScroll, { passive: true });
  window.addEventListener("emd-preview-scroll", onPreviewScroll);

  // 大纲/搜索/状态栏跳转到某行（兼容纯数字行号或 { line, col } 对象）
  const onGoto = (e: Event) => {
    const d = (e as CustomEvent<number | { line: number; col?: number }>).detail;
    if (typeof d === "number") gotoLine(d, true);
    else if (d && typeof d.line === "number") gotoLine(d.line, true, d.col);
  };
  const onBookmarksChanged = () => {
    if (!view || isMd.value || !editor.activePath) return;
    const v = view;
    const p = editor.activePath;
    void import("../../lib/bookmarks").then((m) => m.syncEditorBookmarks(v, p));
  };
  const onToggleBlame = (e: Event) => {
    blameEnabled = !!(e as CustomEvent<boolean>).detail;
    if (!view || isMd.value || !editor.activePath) return;
    const v = view;
    const p = editor.activePath;
    void import("../../lib/editorVcs").then((m) => m.setEditorBlameVisible(v, p, blameEnabled));
  };
  const onVcsRefresh = () => {
    if (!view || isMd.value || !editor.activePath) return;
    const v = view;
    const p = editor.activePath;
    void import("../../lib/editorVcs").then((m) => {
      m.clearBlameCache();
      void m.refreshVcsLineChanges(v, p);
      if (blameEnabled) void m.setEditorBlameVisible(v, p, true);
    });
  };
  window.addEventListener("emd-goto-line", onGoto);
  window.addEventListener("emd-bookmarks-changed", onBookmarksChanged);
  window.addEventListener("emd-toggle-blame", onToggleBlame);
  window.addEventListener("emd-vcs-refreshed", onVcsRefresh);
  window.addEventListener("emd-format", onFormatEvent);
  window.addEventListener("emd-insert-text", onInsertText);
  window.addEventListener("emd-replace-selection", onReplaceSelection);
  onUnmounted(() => {
    if (selRaf) cancelAnimationFrame(selRaf);
    if (edScrollRaf) cancelAnimationFrame(edScrollRaf);
    scroller.removeEventListener("scroll", onEdScroll);
    window.removeEventListener("emd-preview-scroll", onPreviewScroll);
    window.removeEventListener("emd-goto-line", onGoto);
    window.removeEventListener("emd-bookmarks-changed", onBookmarksChanged);
    window.removeEventListener("emd-toggle-blame", onToggleBlame);
    window.removeEventListener("emd-vcs-refreshed", onVcsRefresh);
    window.removeEventListener("emd-format", onFormatEvent);
    window.removeEventListener("emd-insert-text", onInsertText);
    window.removeEventListener("emd-replace-selection", onReplaceSelection);
  });
});

onUnmounted(() => {
  if (flashTimer) window.clearTimeout(flashTimer);
  if (hoverRaf) cancelAnimationFrame(hoverRaf);
  hoverLastEvent = null;
  flushDocNow();
  editor.registerLiveFlush(null);
  view?.destroy();
  view = null;
});

// 切换文件 → 先刷写上一个文件的节流缓冲，再重建新文档
watch(
  () => editor.openToken,
  () => {
    if (boundDocPath && boundDocPath !== editor.activePath) {
      flushDocNow();
    } else if (docSyncTimer) {
      clearTimeout(docSyncTimer);
      docSyncTimer = null;
      docPendingFlush = false;
    }
    syncing = true;
    try {
      view?.setState(makeState());
    } finally {
      syncing = false;
    }
    // 代码文件：异步加载语言包
    loadLanguage();
    syncPropsUnicode();
    syncMdExtensions();
    // 文件类型可能变化（md ↔ 代码），同步配色主题变量
    syncThemeVars();
    // 反链等行号跳转：纯源码模式没有预览组件兜底，这里直接定位；
    // 有锚点时留给预览组件处理
    const jump = editor.pendingJump;
    if (jump?.line !== undefined) {
      editor.pendingJump = jump.anchor ? { anchor: jump.anchor } : null;
      gotoLine(jump.line, true);
    }
  },
);

// .properties Unicode 转义解码开关即时重配
watch(
  () => editor.decodePropsUnicode,
  () => {
    syncPropsUnicode();
  },
);

// 代码文件自动折行开关即时重配（零重建）
watch(
  () => editor.codeWordWrap,
  (on) => {
    if (!view || isMd.value) return;
    view.dispatch({ effects: wrapComp.reconfigure(on ? [EditorView.lineWrapping] : []) });
  },
);

// 外部写入（属性面板 / 模板插入 / 外部 Agent 与 CLI 修改磁盘后自动热同步）→ 增量同步到编辑器
// 关键防串写：仅在 boundDocPath === editor.activePath 时同步，且必须置 syncing = true，
// 并使用最小前后缀差异区间替换，避免全量替换导致视口跳回顶部或丢失光标位置。
watch(
  () => editor.content,
  (c) => {
    if (!view || syncing || boundDocPath !== editor.activePath) return;
    const cur = view.state.doc.toString();
    if (cur === c) return;
    let start = 0;
    const minLen = Math.min(cur.length, c.length);
    while (start < minLen && cur.charCodeAt(start) === c.charCodeAt(start)) start++;
    let endCur = cur.length;
    let endNew = c.length;
    while (endCur > start && endNew > start && cur.charCodeAt(endCur - 1) === c.charCodeAt(endNew - 1)) {
      endCur--;
      endNew--;
    }
    const prevScroll = view.scrollDOM.scrollTop;
    syncing = true;
    try {
      view.dispatch({
        changes: { from: start, to: endCur, insert: c.slice(start, endNew) },
      });
      view.scrollDOM.scrollTop = prevScroll;
    } finally {
      syncing = false;
    }
  },
);

// 代码保存完成后即时刷新行级修改高亮与提交追溯缓存
watch(
  () => editor.saving,
  (saving, prev) => {
    if (prev && !saving && view && !isMd.value && editor.activePath) {
      const v = view;
      const p = editor.activePath;
      void import("../../lib/editorVcs").then((m) => {
        m.clearBlameCache(p);
        void m.refreshVcsLineChanges(v, p);
      });
    }
  },
);

// 代码配色主题 / 界面主题（auto 跟随）变化 → 即时换肤（只换变量，不重建编辑器）
watch(
  () => [settings.data.code_theme, settings.data.theme],
  () => syncThemeVars(),
);
</script>

<style scoped>
.se-wrap {
  position: relative;
  height: 100%;
  width: 100%;
  min-height: 0;
}
.se-ai-bar {
  position: absolute;
  z-index: 30;
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 2px 4px;
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  background: var(--background-secondary);
  box-shadow: var(--shadow-l1);
  animation: gd-in var(--anim-enter);
}
.se-ai-act {
  height: 22px;
  padding: 0 7px;
  border-radius: var(--radius-s);
  font-size: 11px;
  font-weight: 500;
  color: var(--text-normal);
  white-space: nowrap;
  transition: background var(--anim-hover), color var(--anim-hover), transform var(--anim-press);
}
.se-ai-act:hover {
  background: var(--background-modifier-hover);
}
.se-ai-act.is-primary {
  background: var(--interactive-accent);
  color: var(--text-on-accent);
  font-weight: 600;
}
.se-ai-act.is-primary:hover {
  background: var(--interactive-accent-hover);
}
.se-ai-act:active {
  transform: scale(0.96);
}
@media (hover: none) {
  .se-ai-act:active {
    transform: none;
  }
}
.se-ai-sep {
  width: 1px;
  height: 12px;
  margin: 0 2px;
  background: var(--background-modifier-border);
}
/* 行内幽灵代码预测样式 */
:deep(.cm-ghost-wrap) {
  pointer-events: none;
  user-select: none;
}
:deep(.cm-ghost-text) {
  color: var(--text-faint);
  opacity: 0.78;
  font-style: italic;
  white-space: pre;
}
:deep(.cm-ghost-tab) {
  display: inline-block;
  margin-left: 6px;
  padding: 0 4px;
  border-radius: 3px;
  border: 1px solid var(--background-modifier-border);
  background: var(--background-secondary);
  color: var(--text-faint);
  font-family: var(--font-ui);
  font-size: 9px;
  font-style: normal;
  line-height: 14px;
  vertical-align: middle;
}


/* ---- Alt+点击跳定义：选择器 ---- */
.gd-pick {
  position: absolute;
  z-index: 40;
  width: 300px;
  max-width: 90%;
  padding: 4px;
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  background: var(--background-secondary);
  box-shadow: var(--shadow-l2);
  animation: gd-in var(--anim-enter);
}
@keyframes gd-in {
  from {
    opacity: 0;
    transform: translateY(-4px);
  }
}
/* 头/名/容器共用省略号 */
.gd-pick-word,
.gd-pick-name,
.gd-pick-ct {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.gd-pick-hd {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 8px 6px;
  border-bottom: 1px solid var(--background-modifier-border);
}
.gd-pick-word {
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--text-normal);
}
.gd-pick-row {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  padding: 4px 6px;
  border: 0;
  border-radius: var(--radius-s);
  background: transparent;
  color: var(--text-normal);
  font-size: 12px;
  text-align: left;
  cursor: pointer;
  transition: background var(--anim-hover);
}
.gd-pick-row:hover,
.gd-pick-row.is-active {
  background: var(--background-modifier-hover);
}
/* scoped 组件必须自带按压反馈（anim.css 全局选择器命不中） */
.gd-pick-row:active {
  transform: scale(0.98);
}
@media (hover: none) {
  .gd-pick-row:active {
    transform: none;
  }
}
.gd-pick-kind {
  flex-shrink: 0;
  width: 16px;
  height: 16px;
  display: grid;
  place-items: center;
  border-radius: var(--radius-s);
  background: var(--interactive-accent-hover-alt);
  color: var(--text-accent);
  font-family: var(--font-mono);
  font-size: 10px;
  font-weight: 700;
}
.gd-pick-main {
  display: flex;
  align-items: baseline;
  gap: 5px;
  min-width: 0;
}
.gd-pick-name {
  font-family: var(--font-mono);
}
.gd-pick-ct,
.gd-pick-path {
  font-size: 10px;
  color: var(--text-faint);
}
.gd-pick-path {
  margin-left: auto;
  flex-shrink: 0;
}
/* 找不到定义时的瞬时提示（过渡复用 anim.css 的 .emd-fade-*） */
.gd-flash {
  position: absolute;
  top: 10px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 45;
  padding: 5px 12px;
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  background: var(--background-secondary);
  color: var(--text-muted);
  font-size: 12px;
  box-shadow: var(--shadow-l1);
  pointer-events: none;
}
</style>

<style>
.cm-host {
  height: 100%;
  width: 100%;
  min-height: 0;
  overflow: hidden;
  contain: layout style;
}
.cm-host .cm-editor {
  height: 100%;
}
.cm-host .cm-scroller {
  overflow-y: auto;
  /* 代码配色主题变量优先（lib/editorThemes.ts），未设置时回落 UI 令牌（md 等场景） */
  background: var(--code-bg, var(--background-primary));
  color: var(--code-fg, var(--text-normal));
}
.cm-host .cm-gutters {
  display: none;
}
/* Alt 按下时，光标下标识符提示「可跳转」（仅描边，不动 color 以免与主题高亮打架） */
.cm-host .cm-goto-def-hint {
  text-decoration: underline;
  text-decoration-style: dotted;
  text-decoration-color: var(--interactive-accent);
  text-underline-offset: 3px;
  cursor: pointer;
}
.cm-host .cm-prop-unicode {
  border-bottom: 1px dashed var(--background-modifier-border-hover);
}
/* 代码文件：显示行号/折叠/提交追溯槽（必须 flex 横向排布，避免多列错位） */
.cm-host.is-code .cm-gutters {
  display: flex;
  background: var(--code-bg, var(--background-primary));
  border-right: 1px solid var(--code-border, var(--background-modifier-border));
  color: var(--code-gutter-fg, var(--text-muted));
  font-family: var(--font-mono);
  font-size: calc(12px * var(--font-scale));
}
.cm-host.is-code .cm-lineNumbers {
  min-width: 42px;
}
.cm-host.is-code .cm-lineNumbers .cm-gutterElement {
  padding: 0 8px 0 10px;
  text-align: right;
  opacity: 0.72;
}
.cm-host.is-code .cm-activeLineGutter {
  background: var(--code-line, var(--background-primary-alt));
  color: var(--code-fg, var(--text-normal));
  opacity: 1 !important;
  font-weight: 600;
}
.cm-host.is-code .cm-foldGutter span {
  color: var(--text-faint);
}
.cm-host.is-code .cm-foldGutter span:hover {
  color: var(--text-normal);
}
.cm-host .cm-activeLine {
  background: var(--code-line, var(--background-primary-alt));
}
/* wikilink / embed / tag 着色（Obsidian 风格） */
.cm-wikilink {
  color: var(--link-color);
}
.cm-embed-mark {
  color: var(--text-accent);
}
.cm-mdtag {
  color: var(--tag-color);
  background: var(--tag-background);
  border-radius: var(--radius-s);
  padding: 0 2px;
}
.cm-mark {
  background: rgba(255, 208, 0, 0.28);
  border-radius: var(--radius-s);
  padding: 0 2px;
}
.cm-host .cm-selectionBackground,
.cm-host .cm-content ::selection {
  background: var(--code-selection, var(--selection-background)) !important;
}
.cm-host .cm-tooltip {
  background: var(--background-secondary) !important;
  color: var(--text-normal) !important;
  border: 1px solid var(--background-modifier-border) !important;
  border-radius: var(--radius-m);
  box-shadow: var(--shadow-l2);
  overflow: hidden;
}
.cm-host .cm-tooltip.cm-tooltip-autocomplete {
  min-width: 240px;
  max-width: 440px;
  padding: 4px;
  animation: cm-ac-in var(--dur-fast) var(--anim-ease-out);
}
@keyframes cm-ac-in {
  from {
    opacity: 0;
    transform: translateY(-3px);
  }
}
.cm-host .cm-tooltip-autocomplete > ul {
  font-family: var(--font-ui);
  max-height: 264px;
}
.cm-host .cm-tooltip-autocomplete > ul > li {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 4px 8px !important;
  border-radius: var(--radius-s);
  line-height: 1.35;
}
.cm-host .cm-tooltip-autocomplete > ul > li[aria-selected] {
  background: var(--interactive-accent-hover-alt) !important;
  color: var(--text-normal) !important;
}
.cm-host .cm-completionIcon {
  width: 17px !important;
  height: 17px !important;
  padding: 0 !important;
  margin: 0 !important;
  border-radius: var(--radius-s);
  background: var(--background-modifier-hover);
  color: var(--text-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-family: var(--font-mono);
  font-size: 10px;
  font-weight: 700;
  font-style: normal;
  flex-shrink: 0;
  opacity: 0.95;
}
.cm-host .cm-completionIcon:after {
  content: "·";
}
.cm-host .cm-completionIcon-keyword {
  color: var(--code-kw, var(--text-accent));
}
.cm-host .cm-completionIcon-keyword:after {
  content: "K";
}
.cm-host .cm-completionIcon-class,
.cm-host .cm-completionIcon-type {
  color: var(--code-type, var(--text-success));
}
.cm-host .cm-completionIcon-class:after,
.cm-host .cm-completionIcon-type:after {
  content: "C";
}
.cm-host .cm-completionIcon-interface:after {
  content: "I";
}
.cm-host .cm-completionIcon-enum:after {
  content: "E";
}
.cm-host .cm-completionIcon-method,
.cm-host .cm-completionIcon-function {
  color: var(--code-func, var(--text-warning));
}
.cm-host .cm-completionIcon-method:after,
.cm-host .cm-completionIcon-function:after {
  content: "M";
}
.cm-host .cm-completionIcon-property:after {
  content: "P";
}
.cm-host .cm-completionIcon-variable:after {
  content: "V";
}
.cm-host .cm-completionIcon-constant {
  color: var(--code-meta, var(--text-accent));
}
.cm-host .cm-completionIcon-constant:after {
  content: "@";
}
.cm-host .cm-completionIcon-text {
  color: var(--text-accent);
  background: var(--interactive-accent-hover-alt);
}
.cm-host .cm-completionIcon-text:after {
  content: "S";
}
.cm-host .cm-completionLabel {
  font-family: var(--font-mono);
  font-size: 13px;
  color: var(--text-normal);
  flex-shrink: 0;
}
.cm-host .cm-completionMatchedText {
  color: var(--text-accent);
  text-decoration: none !important;
  font-weight: 600;
}
.cm-host .cm-completionDetail {
  margin-left: auto !important;
  padding-left: 12px;
  font-family: var(--font-ui);
  font-style: normal !important;
  font-size: 11px;
  color: var(--text-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.cm-host .cm-panels,
.cm-host .cm-panel.cm-search {
  background: var(--background-secondary) !important;
  color: var(--text-normal) !important;
  border-color: var(--background-modifier-border) !important;
}
.cm-host .cm-panel.cm-search input,
.cm-host .cm-panel.cm-search button {
  background: var(--background-primary) !important;
  color: var(--text-normal) !important;
  border: 1px solid var(--background-modifier-border) !important;
  border-radius: var(--radius-s);
}
</style>
