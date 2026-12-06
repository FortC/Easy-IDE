import { defineStore } from "pinia";
import { api } from "../ipc/tauri";
import type { EditMode } from "../types";
import { useVaultStore } from "./vault";
import { useUiStore } from "./ui";

/** 每个标签的文档状态 */
interface DocState {
  content: string;
  /** 已保存到磁盘的内容（判断脏状态） */
  savedContent: string;
  /** 临时打开时的原始文件绝对路径；保存时除写临时副本外，还回写该文件 */
  originAbs?: string | null;
  /** 会话恢复的非活动标签惰性占位：首次点击激活时再读磁盘，显著降低多标签启动内存与 IO */
  unloaded?: boolean;
}

/** 会话恢复上限：防止历史项目一次拉起过多标签 */
const MAX_SESSION_TABS = 12;
const DECODE_PROPS_KEY = "easyide-decode-props";
const CODE_WRAP_KEY = "easyide-code-wrap";

function loadDecodeProps(): boolean {
  try {
    const v = localStorage.getItem(DECODE_PROPS_KEY);
    return v === null ? true : v === "1";
  } catch {
    return true;
  }
}

function loadCodeWrap(): boolean {
  try {
    return localStorage.getItem(CODE_WRAP_KEY) === "1";
  } catch {
    return false;
  }
}

let _liveFlushFn: (() => void) | null = null;
/** 按文件维度的自动保存计时器与写盘串行链（避免多文件互清定时器、并发保存乱序覆盖） */
const _saveTimers = new Map<string, ReturnType<typeof setTimeout>>();
const _saveChains = new Map<string, Promise<void>>();
let _savingCount = 0;

function clearAllSaveTimers() {
  for (const t of _saveTimers.values()) clearTimeout(t);
  _saveTimers.clear();
}

function clearSaveTimer(path: string) {
  const t = _saveTimers.get(path);
  if (t) {
    clearTimeout(t);
    _saveTimers.delete(path);
  }
}

/** 当前打开的标签集合与编辑模式（多标签 + 固定标签 + 延迟同步缓冲） */
export const useEditorStore = defineStore("editor", {
  state: () => ({
    /** 打开的标签（相对路径，有序） */
    tabs: [] as string[],
    /** 最近打开的文件路径（MRU 顺序，供 IDEA Ctrl+E 使用） */
    recentFiles: [] as string[],
    /** 最近关闭的标签栈（供 IDEA Ctrl+Shift+T 恢复使用） */
    closedTabs: [] as string[],
    /** 上次产生代码编辑的文件与行号（供 IDEA Ctrl+Shift+Backspace 跳回） */
    lastEditLoc: null as { path: string; line: number } | null,
    /** 固定的标签（仿 IDEA Pin Tab：排前且关闭其他/未修改时不误关） */
    pinned: {} as Record<string, true>,
    /** 每个标签的文档内容 */
    docs: {} as Record<string, DocState>,
    /** 编辑器节流同步窗口期的即时脏标记（避免每次按键都整篇 doc.toString()） */
    liveDirty: {} as Record<string, boolean>,
    activePath: "" as string,
    mode: "split" as EditMode,
    saving: false,
    /** .properties 文件是否将 \uXXXX 转义实时显示为可读中文（默认开启） */
    decodePropsUnicode: loadDecodeProps(),
    /** 代码文件是否开启自动软折行（适合查看长连接串/长 SQL/长日志，默认关闭） */
    codeWordWrap: loadCodeWrap(),
    /** 每次切换活动文档递增，供编辑器组件感知"切换文件" */
    openToken: 0,
    /** 切换后跳转目标：定位到某行/锚点 */
    pendingJump: null as { line?: number; anchor?: string } | null,
    /** 当前光标位置与选区长度（1 基，供状态栏 IDEA 风格行列显示） */
    cursorLine: 1,
    cursorCol: 1,
    selectionChars: 0,
    /** 当前文件自动识别的缩进风格（Tab / 2 空格 / 4 空格） */
    indentLabel: "4 空格",
  }),
  getters: {
    isOpen: (s) => s.activePath !== "",
    doc: (s) => s.docs[s.activePath] ?? null,
    content(): string {
      return this.doc?.content ?? "";
    },
    savedContent(): string {
      return this.doc?.savedContent ?? "";
    },
    isDirty(): boolean {
      if (this.activePath && this.liveDirty[this.activePath]) return true;
      const d = this.doc;
      return !!d && !d.unloaded && d.content !== d.savedContent;
    },
    /** 某个标签是否为脏（标签栏圆点） */
    tabDirty: (s) => (path: string) => {
      if (s.liveDirty[path]) return true;
      const d = s.docs[path];
      return !!d && !d.unloaded && d.content !== d.savedContent;
    },
    /** 某个标签是否已固定 */
    isPinned: (s) => (path: string) => !!s.pinned[path],
    /** 当前文档换行符格式（LF / CRLF） */
    lineEnding(): "CRLF" | "LF" {
      return this.content.includes("\r\n") ? "CRLF" : "LF";
    },
    wordCount: (s) => {
      if (!s.activePath || !/\.(md|markdown)$/i.test(s.activePath)) return 0;
      const raw = s.docs[s.activePath]?.content ?? "";
      if (!raw) return 0;
      const text = raw
        .replace(/[#*`~\[\]()!>-]/g, " ")
        .replace(/\s+/g, " ")
        .trim();
      if (!text) return 0;
      const cjk = (text.match(/[\u4e00-\u9fff\u3400-\u4dbf]/g) || []).length;
      const words = text
        .replace(/[\u4e00-\u9fff\u3400-\u4dbf]/g, " ")
        .split(/\s+/)
        .filter(Boolean).length;
      return cjk + words;
    },
  },
  actions: {
    /** 注册活动编辑器的即时刷写钩子（切标签/保存/关闭前先把 CM6 最新缓冲推入 store） */
    registerLiveFlush(fn: (() => void) | null) {
      _liveFlushFn = fn;
    },
    setCursor(line: number, col: number, selectionChars: number) {
      if (this.cursorLine !== line) this.cursorLine = line;
      if (this.cursorCol !== col) this.cursorCol = col;
      if (this.selectionChars !== selectionChars) this.selectionChars = selectionChars;
    },
    flushLiveEditor() {
      _liveFlushFn?.();
    },
    /** 按键时轻量标记当前文档已脏并启动自动保存计时（免除每次按键拷贝数 MB 字符串） */
    markLiveDirty(path?: string) {
      const p = path || this.activePath;
      if (!p) return;
      if (!this.liveDirty[p]) this.liveDirty[p] = true;
      this.lastEditLoc = { path: p, line: this.cursorLine };
      this.scheduleSave(p);
    },
    touchRecent(path: string) {
      if (!path) return;
      this.recentFiles = [path, ...this.recentFiles.filter((p) => p !== path)].slice(0, 30);
    },
    removeRecentFile(path: string) {
      this.recentFiles = this.recentFiles.filter((p) => p !== path);
      this.persistSession();
    },
    /** 仿 IDEA Ctrl+Shift+T：恢复最近关闭的标签页 */
    async reopenClosedTab(): Promise<string | null> {
      while (this.closedTabs.length > 0) {
        const p = this.closedTabs.pop()!;
        if (this.tabs.includes(p)) continue;
        try {
          await this.openNote(p);
          return p;
        } catch {
          /* 文件可能已被删除，继续取上一条 */
        }
      }
      return null;
    },
    /** 一键转换当前文档换行符（LF ↔ CRLF） */
    toggleLineEnding(): "CRLF" | "LF" | null {
      if (!this.activePath) return null;
      this.flushLiveEditor();
      const target: "CRLF" | "LF" = this.lineEnding === "CRLF" ? "LF" : "CRLF";
      const next =
        target === "CRLF"
          ? this.content.replace(/\r?\n/g, "\r\n")
          : this.content.replace(/\r\n/g, "\n");
      this.setContent(next);
      return target;
    },
    toggleDecodeProps() {
      this.decodePropsUnicode = !this.decodePropsUnicode;
      try {
        localStorage.setItem(DECODE_PROPS_KEY, this.decodePropsUnicode ? "1" : "0");
      } catch {
        /* 忽略 */
      }
    },
    toggleCodeWordWrap() {
      this.codeWordWrap = !this.codeWordWrap;
      try {
        localStorage.setItem(CODE_WRAP_KEY, this.codeWordWrap ? "1" : "0");
      } catch {
        /* 忽略 */
      }
    },
    togglePin(path: string) {
      if (!this.tabs.includes(path)) return;
      if (this.pinned[path]) {
        delete this.pinned[path];
      } else {
        this.pinned[path] = true;
        // 仿 IDEA：新固定的标签自动归拢到固定区末尾
        const idx = this.tabs.indexOf(path);
        let insertAt = 0;
        while (insertAt < this.tabs.length && this.tabs[insertAt] !== path && this.pinned[this.tabs[insertAt]]) {
          insertAt++;
        }
        if (idx > insertAt) {
          const next = [...this.tabs];
          next.splice(idx, 1);
          next.splice(insertAt, 0, path);
          this.tabs = next;
        }
      }
      this.persistSession();
    },
    /** 打开文件：已有标签则激活，否则新增标签；切换前自动刷写上一个脏标签 */
    async openNote(
      rawPath: string,
      jump: { line?: number; anchor?: string } | null = null,
      originAbs: string | null = null,
    ) {
      const path = rawPath.replace(/\\/g, "/");
      this.flushLiveEditor();
      if (this.activePath && this.activePath !== path && this.isDirty) {
        void this.save(this.activePath);
      }
      if (!this.docs[path]) {
        const content = await api.readTextFile(path);
        this.docs[path] = { content, savedContent: content, originAbs, unloaded: false };
        this.tabs = [...this.tabs, path];
      } else if (this.docs[path].unloaded) {
        const content = await api.readTextFile(path);
        this.docs[path] = {
          content,
          savedContent: content,
          originAbs: originAbs ?? this.docs[path].originAbs,
          unloaded: false,
        };
      } else if (originAbs && this.docs[path].originAbs !== originAbs) {
        this.docs[path].originAbs = originAbs;
      }
      this.activePath = path;
      this.touchRecent(path);
      this.pendingJump = jump;
      this.openToken++;
      this.persistSession();
    },
    /** 激活已有标签（切换前刷写当前脏标签；惰性占位标签在首次激活时按需读盘） */
    async activateTab(path: string) {
      const existing = this.docs[path];
      if (!existing || path === this.activePath) return;
      this.flushLiveEditor();
      if (this.activePath && this.isDirty) {
        void this.save(this.activePath);
      }
      if (existing.unloaded) {
        try {
          const content = await api.readTextFile(path);
          if (!this.docs[path]) return;
          this.docs[path] = {
            content,
            savedContent: content,
            originAbs: existing.originAbs,
            unloaded: false,
          };
        } catch {
          // 磁盘上已被外部删掉：清理该失效标签
          await this.closeTab(path);
          return;
        }
      }
      this.activePath = path;
      this.touchRecent(path);
      this.pendingJump = null;
      this.openToken++;
      this.persistSession();
    },
    /** 拖拽排序：把 from 位置的标签移动到 to 位置 */
    moveTab(from: number, to: number) {
      if (from === to || from < 0 || from >= this.tabs.length) return;
      const next = [...this.tabs];
      const [moved] = next.splice(from, 1);
      next.splice(Math.max(0, Math.min(next.length, to)), 0, moved);
      this.tabs = next;
      this.persistSession();
    },
    /** 关闭标签（脏内容先保存，临时文件同样回写原文件） */
    async closeTab(path: string) {
      if (path === this.activePath) this.flushLiveEditor();
      const d = this.docs[path];
      if (d && !d.unloaded && d.content !== d.savedContent) {
        try {
          await this.persistDoc(path, d);
        } catch {
          /* 保存失败也要允许关标签，尽力保存后放弃 */
        }
      }
      const idx = this.tabs.indexOf(path);
      if (idx >= 0) {
        this.closedTabs = [...this.closedTabs.filter((p) => p !== path), path].slice(-20);
      }
      this.tabs = this.tabs.filter((p) => p !== path);
      delete this.docs[path];
      delete this.liveDirty[path];
      delete this.pinned[path];
      if (this.activePath === path) {
        const nextPath = this.tabs[Math.min(idx, this.tabs.length - 1)] ?? "";
        if (nextPath && this.docs[nextPath]?.unloaded) {
          this.activePath = "";
          await this.activateTab(nextPath);
        } else {
          this.activePath = nextPath;
          this.openToken++;
        }
      }
      this.persistSession();
    },
    /** 关闭除指定标签及固定标签外的全部 */
    async closeOthers(keep: string) {
      for (const p of [...this.tabs]) {
        if (p !== keep && !this.pinned[p]) await this.closeTab(p);
      }
    },
    /** 关闭指定标签右侧的所有未固定标签 */
    async closeRight(path: string) {
      const idx = this.tabs.indexOf(path);
      if (idx < 0) return;
      for (const p of [...this.tabs].slice(idx + 1)) {
        if (!this.pinned[p]) await this.closeTab(p);
      }
    },
    /** 仿 IDEA：关闭全部未修改且未固定的标签 */
    async closeUnmodified() {
      this.flushLiveEditor();
      for (const p of [...this.tabs]) {
        if (!this.pinned[p] && !this.tabDirty(p)) {
          await this.closeTab(p);
        }
      }
    },
    /** 关闭全部（若有未固定标签则保留固定标签；若全部都是固定标签则全部关闭） */
    async closeAll() {
      const unpinned = this.tabs.filter((p) => !this.pinned[p]);
      const targets = unpinned.length > 0 ? unpinned : [...this.tabs];
      for (const p of targets) {
        await this.closeTab(p);
      }
    },
    /** Ctrl+Tab 循环切换 */
    cycleTab(dir: 1 | -1) {
      const n = this.tabs.length;
      if (n < 2) return;
      const idx = this.tabs.indexOf(this.activePath);
      const next = this.tabs[(idx + dir + n) % n];
      this.activateTab(next);
    },
    setContent(c: string, targetPath?: string) {
      const path = targetPath || this.activePath;
      const d = path ? this.docs[path] : null;
      if (!path || !d) return;
      d.content = c;
      this.liveDirty[path] = c !== d.savedContent;
      if (c !== d.savedContent) {
        this.scheduleSave(path);
      }
    },
    scheduleSave(targetPath?: string) {
      const path = targetPath || this.activePath;
      if (!path) return;
      clearSaveTimer(path);
      _saveTimers.set(
        path,
        setTimeout(() => {
          _saveTimers.delete(path);
          void this.save(path);
        }, 400),
      );
    },
    /** 统一落盘：先写工作区内文件；临时打开的文档再回写原始文件 */
    async persistDoc(path: string, d: DocState) {
      await api.writeTextFile(path, d.content);
      if (d.originAbs) {
        const ok = await api.saveTempBack(path, d.content);
        if (!ok) throw new Error("临时文件的原始来源记录丢失，无法回写");
      }
    },
    async save(targetPath?: string) {
      const path = targetPath || this.activePath;
      if (!path) return;
      if (path === this.activePath) {
        this.flushLiveEditor();
      }
      clearSaveTimer(path);
      const prev = _saveChains.get(path) ?? Promise.resolve();
      const run = prev
        .catch(() => undefined)
        .then(async () => {
          const d = this.docs[path];
          if (!d || d.unloaded || d.content === d.savedContent) {
            this.liveDirty[path] = false;
            return;
          }
          const snap = d.content;
          _savingCount++;
          this.saving = true;
          try {
            await this.persistDoc(path, { ...d, content: snap });
            const cur = this.docs[path];
            if (cur) {
              cur.savedContent = snap;
              const stillDirty = cur.content !== snap;
              this.liveDirty[path] = stillDirty;
              if (stillDirty) {
                this.scheduleSave(path);
              }
            }
          } catch (e) {
            useUiStore().notify(`保存失败：${String(e)}`, "error");
          } finally {
            _savingCount = Math.max(0, _savingCount - 1);
            this.saving = _savingCount > 0;
          }
        });
      _saveChains.set(path, run);
      await run;
      if (_saveChains.get(path) === run) _saveChains.delete(path);
    },
    cycleMode() {
      const order: EditMode[] = ["source", "split", "preview"];
      const next = order[(order.indexOf(this.mode) + 1) % order.length];
      this.setMode(next);
    },
    setMode(m: EditMode) {
      this.mode = m;
      this.persistSession();
    },
    reset() {
      clearAllSaveTimers();
      _saveChains.clear();
      _savingCount = 0;
      this.saving = false;
      this.tabs = [];
      this.recentFiles = [];
      this.closedTabs = [];
      this.lastEditLoc = null;
      this.pinned = {};
      this.docs = {};
      this.liveDirty = {};
      this.activePath = "";
      this.pendingJump = null;
      this.openToken++;
    },
    /** 文件被重命名后同步当前标签 */
    renameSelf(newPath: string) {
      if (!this.activePath) return;
      this.renamePath(this.activePath, newPath);
    },
    /** 同步任一文件或目录的重命名（支持文件夹下全部已打开子标签及固定状态一并迁移） */
    renamePath(oldRaw: string, newRaw: string) {
      const oldPath = oldRaw.replace(/\\/g, "/");
      const newPath = newRaw.replace(/\\/g, "/");
      const prefix = `${oldPath}/`;
      const mapPath = (p: string) =>
        p === oldPath ? newPath : p.startsWith(prefix) ? `${newPath}/${p.slice(prefix.length)}` : p;
      let changed = false;
      const docs: Record<string, DocState> = {};
      for (const [k, v] of Object.entries(this.docs)) {
        const nk = mapPath(k);
        if (nk !== k) changed = true;
        docs[nk] = v;
      }
      if (!changed) return;
      const pinned: Record<string, true> = {};
      for (const k of Object.keys(this.pinned)) {
        pinned[mapPath(k)] = true;
      }
      const liveDirty: Record<string, boolean> = {};
      for (const [k, v] of Object.entries(this.liveDirty)) {
        if (v) liveDirty[mapPath(k)] = true;
      }
      this.docs = docs;
      this.pinned = pinned;
      this.liveDirty = liveDirty;
      this.tabs = this.tabs.map(mapPath);
      if (this.activePath) {
        this.activePath = mapPath(this.activePath);
      }
      this.persistSession();
    },
    /** 文件或文件夹被删除后直接丢弃对应标签与内存缓冲（绝不调 closeTab 触发保存，防止已删文件复活） */
    removePath(rawPath: string) {
      const path = rawPath.replace(/\\/g, "/");
      const prefix = `${path}/`;
      const isHit = (p: string) => p === path || p.startsWith(prefix);
      if (!this.tabs.some(isHit)) return;
      const activeIdx = this.tabs.indexOf(this.activePath);
      for (const k of Object.keys(this.docs)) {
        if (isHit(k)) {
          clearSaveTimer(k);
          delete this.docs[k];
        }
      }
      for (const k of Object.keys(this.pinned)) {
        if (isHit(k)) delete this.pinned[k];
      }
      for (const k of Object.keys(this.liveDirty)) {
        if (isHit(k)) delete this.liveDirty[k];
      }
      this.tabs = this.tabs.filter((p) => !isHit(p));
      if (this.activePath && isHit(this.activePath)) {
        this.activePath = this.tabs[Math.min(Math.max(0, activeIdx), this.tabs.length - 1)] ?? "";
        this.pendingJump = null;
        this.openToken++;
      }
      this.persistSession();
    },
    /** 外部写入（Agent 提案落盘、CLI 修改或磁盘监听刷新）后同步标签内容；默认原位增量更新，保留光标与滚动位置 */
    reloadDoc(path: string, content: string, resetView = false) {
      const d = this.docs[path];
      if (!d) return;
      clearSaveTimer(path);
      d.content = content;
      d.savedContent = content;
      d.unloaded = false;
      this.liveDirty[path] = false;
      if (resetView && this.activePath === path) {
        this.pendingJump = null;
        this.openToken++;
      }
    },
    sessionKey(): string {
      const root = useVaultStore().root;
      return root ? `easyide.session:${root}` : "";
    },
    persistSession() {
      const key = this.sessionKey();
      if (!key) return;
      try {
        const origins: Record<string, string> = {};
        for (const p of this.tabs) {
          const o = this.docs[p]?.originAbs;
          if (o) origins[p] = o;
        }
        const pinnedList = Object.keys(this.pinned).filter((p) => this.tabs.includes(p));
        localStorage.setItem(
          key,
          JSON.stringify({
            tabs: this.tabs,
            recent: this.recentFiles,
            pinned: pinnedList,
            active: this.activePath,
            mode: this.mode,
            origins,
          }),
        );
      } catch {
        /* 配额满等异常不致命 */
      }
    },
    /** 打开工作区后恢复上次会话：仅立即读取当前活动标签，其余非活动标签按需懒加载，大幅降低启动内存与磁盘 IO */
    async restoreSession() {
      const key = this.sessionKey();
      if (!key) return;
      let saved: {
        tabs?: string[];
        recent?: string[];
        pinned?: string[];
        active?: string;
        mode?: EditMode;
        origins?: Record<string, string>;
      } | null = null;
      try {
        saved = JSON.parse(localStorage.getItem(key) || "null");
      } catch {
        return;
      }
      if (!saved || !Array.isArray(saved.tabs) || saved.tabs.length === 0) return;
      const candidates = saved.tabs.slice(0, MAX_SESSION_TABS);
      const preferredActive = candidates.includes(saved.active || "")
        ? saved.active!
        : candidates[candidates.length - 1];

      // 仅对存在性做轻量 stat 检查，只把活动标签的正文读入内存；其余标签留到点击时再读
      const checked = await Promise.all(
        candidates.map(async (p) => {
          if (this.docs[p]) return { path: p, state: this.docs[p] };
          if (p === preferredActive) {
            try {
              const content = await api.readTextFile(p);
              return {
                path: p,
                state: { content, savedContent: content, originAbs: saved?.origins?.[p] ?? null, unloaded: false } as DocState,
              };
            } catch {
              return null;
            }
          }
          try {
            const ok = await api.pathExists(p);
            if (!ok) return null;
            return {
              path: p,
              state: { content: "", savedContent: "", originAbs: saved?.origins?.[p] ?? null, unloaded: true } as DocState,
            };
          } catch {
            return null;
          }
        }),
      );
      const valid: string[] = [];
      for (const item of checked) {
        if (!item) continue;
        this.docs[item.path] = item.state;
        valid.push(item.path);
      }
      this.tabs = valid;
      this.recentFiles = Array.isArray(saved.recent)
        ? saved.recent.filter((p) => typeof p === "string").slice(0, 30)
        : [...valid];
      const pinnedMap: Record<string, true> = {};
      for (const p of saved.pinned ?? []) {
        if (valid.includes(p)) pinnedMap[p] = true;
      }
      this.pinned = pinnedMap;
      const active = valid.includes(preferredActive) ? preferredActive : valid[valid.length - 1];
      if (active) {
        if (this.docs[active]?.unloaded) {
          this.activePath = "";
          await this.activateTab(active);
        } else {
          this.activePath = active;
          this.pendingJump = null;
          this.openToken++;
        }
      }
      if (saved.mode) this.mode = saved.mode;
    },
  },
});
