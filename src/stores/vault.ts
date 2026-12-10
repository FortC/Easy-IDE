import { defineStore } from "pinia";
import { markRaw } from "vue";
import { api } from "../ipc/tauri";
import type { VcsFileStatus } from "../types";
import type { FsEntry, NoteIndex, OpenVaultResult, VaultEntry } from "../types";
import { useNotesIndexStore } from "./notesIndex";
import { useEditorStore } from "./editor";
import { useUiStore } from "./ui";
import { BUILD_DIRS } from "../lib/filetypes";
import { useHotReloadStore } from "./hotReload";
import { useRunConfigStore } from "./runConfigs";
import { t } from "../i18n";

const TREE_PREFS_KEY = "easyide-tree-prefs";

function loadTreePrefs(): { alwaysSelectOpened: boolean; compactDirs: boolean } {
  try {
    const raw = JSON.parse(localStorage.getItem(TREE_PREFS_KEY) || "{}");
    return {
      alwaysSelectOpened: typeof raw.alwaysSelectOpened === "boolean" ? raw.alwaysSelectOpened : true,
      compactDirs: typeof raw.compactDirs === "boolean" ? raw.compactDirs : true,
    };
  } catch {
    return { alwaysSelectOpened: true, compactDirs: true };
  }
}

function saveTreePrefs(prefs: { alwaysSelectOpened: boolean; compactDirs: boolean }) {
  try {
    localStorage.setItem(TREE_PREFS_KEY, JSON.stringify(prefs));
  } catch {
    /* 忽略隐私/配额异常 */
  }
}

const initPrefs = loadTreePrefs();

export const useVaultStore = defineStore("vault", {
  state: () => ({
    opened: false,
    root: "",
    vaultList: [] as VaultEntry[],
    /** 目录缓存：rel path -> children（冻结数组，避免深层响应式代理数千文件节点） */
    dirCache: {} as Record<string, FsEntry[]>,
    /** 已展开的目录 */
    expanded: {} as Record<string, boolean>,
    /** 多选路径表（集中维护，消除递归组件各自挂全局事件监听） */
    multiSelected: {} as Record<string, true>,
    /** 仿 IDEA：始终自动在项目树中定位当前打开文件 */
    alwaysSelectOpened: initPrefs.alwaysSelectOpened,
    /** 仿 IDEA：紧凑空中间目录（自动合并单子目录链，如 src/main/java） */
    compactDirs: initPrefs.compactDirs,
    /** 当前树内聚焦/定位的路径与脉冲高亮路径 */
    focusedTreePath: "",
    flashTreePath: "",
    revealSeq: 0,
    _flashTimer: null as ReturnType<typeof setTimeout> | null,
    /** 版本控制工作区状态（path -> M/A/D/R/?/C），文件树着色用（Git/SVN 统一） */
    vcsFiles: {} as Record<string, string>,
    /** 目录级向上冒泡状态（目录内有任意修改/新增/删除/冲突文件时标亮祖先目录，对标 IDEA） */
    vcsDirStatus: {} as Record<string, string>,
    /** 各目录下已删除的文件列表（parentDir -> [{name, path}]），让目录树也能直观看到删除项 */
    vcsDeletedByDir: {} as Record<string, { name: string; path: string }[]>,
    vcsBranch: "",
    vcsRevision: "",
    /** "git" | "svn" | "none" */
    vcsKind: "none",
    /** 面板手动选择的实现（"git"/"svn"；空 = 自动探测） */
    vcsPreferred: "" as string,
    _vcsTimer: null as ReturnType<typeof setTimeout> | null,
  }),
  getters: {
    multiSelectedPaths: (s): string[] => Object.keys(s.multiSelected),
    multiCount: (s): number => Object.keys(s.multiSelected).length,
  },
  actions: {
    async loadVaultList() {
      this.vaultList = await api.listVaults();
    },
    /** 刷新版本控制状态（打开工作区/文件变化防抖调用） */
    async refreshVcs() {
      try {
        const st = await api.vcsStatus(this.vcsPreferred || null);
        const map: Record<string, string> = {};
        const dirMap: Record<string, string> = {};
        const delMap: Record<string, { name: string; path: string }[]> = {};
        const prio: Record<string, number> = { C: 5, M: 4, R: 4, A: 3, D: 2, "?": 1 };
        for (const f of st.files as VcsFileStatus[]) {
          const norm = f.path.replace(/\\/g, "/").replace(/\/+$/, "");
          if (!norm) continue;
          const s = f.status || "?";
          map[norm] = s;
          // 向上冒泡到每一层祖先目录（对标 IDEA：折叠目录一眼可见是否有改动）
          const parts = norm.split("/");
          for (let i = 1; i < parts.length; i++) {
            const anc = parts.slice(0, i).join("/");
            const prev = dirMap[anc];
            if (!prev || (prio[s] ?? 0) > (prio[prev] ?? 0)) {
              dirMap[anc] = s;
            }
          }
          // 收集已删除文件，使目录树中仍能以灰色删除线 + D 徽标直观呈现
          if (s === "D") {
            const parent = parts.length > 1 ? parts.slice(0, -1).join("/") : "";
            const name = parts[parts.length - 1];
            (delMap[parent] ??= []).push({ name, path: norm });
          }
        }
        this.vcsFiles = markRaw(Object.freeze(map));
        this.vcsDirStatus = markRaw(Object.freeze(dirMap));
        this.vcsDeletedByDir = markRaw(Object.freeze(delMap));
        this.vcsBranch = st.branch;
        this.vcsRevision = st.revision;
        this.vcsKind = (st.kind as "git" | "svn" | "none") || "none";
      } catch {
        this.vcsFiles = {};
        this.vcsDirStatus = {};
        this.vcsDeletedByDir = {};
        this.vcsBranch = "";
        this.vcsRevision = "";
        this.vcsKind = "none";
      }
    },
    /** 面板手动切换实现（git/svn），切不动时回落自动 */
    async switchVcs(kind: string) {
      this.vcsPreferred = kind;
      await this.refreshVcs();
    },
    refreshVcsSoon() {
      if (this._vcsTimer) clearTimeout(this._vcsTimer);
      this._vcsTimer = setTimeout(() => this.refreshVcs(), 600);
    },
    /** 后端已打开 vault（如右键文件打开）时，前端同步状态（先清空旧工作区标签并等待历史会话恢复，避免异步覆盖刚打开的文件） */
    async applyOpened(root: string, notes: NoteIndex[]) {
      const prevRoot = this.root;
      this.root = root;
      this.opened = true;
      useNotesIndexStore().setNotes(notes);
      this.dirCache = {};
      this.expanded = {};
      this.multiSelected = {};
      this.focusedTreePath = "";
      // 工作区换了，符号索引也换了 → B7-A 档联想缓存与旧热部署必须清理
      void import("../lib/localSuggest").then((m) => m.invalidateLocalSuggest());
      if (prevRoot !== root) {
        useHotReloadStore().dispose();
        useRunConfigStore().reset();
        useEditorStore().reset();
        void import("./pkgBatch").then((m) => m.usePkgBatchStore().reset());
        void import("./team").then((m) => m.useTeamStore().reset());
      }
      void this.loadDir("");
      void this.loadVaultList();
      void this.refreshVcs();
      await useEditorStore().restoreSession();
      if (this.alwaysSelectOpened && useEditorStore().activePath) {
        void this.locatePath(useEditorStore().activePath, { flash: false });
      }
    },
    async open(path: string) {
      // 后端在调用期间就会切换工作区；先使旧热编译回调失效，避免其操作新工作区。
      useHotReloadStore().dispose();
      const res: OpenVaultResult = await api.openVault(path);
      this.root = res.root;
      this.opened = true;
      const notes = useNotesIndexStore();
      notes.setNotes(res.notes);
      this.dirCache = {};
      this.expanded = {};
      this.multiSelected = {};
      this.focusedTreePath = "";
      void import("../lib/localSuggest").then((m) => m.invalidateLocalSuggest());
      // 换工作区同样要解除旧接管与旧编辑器标签
      useRunConfigStore().reset();
      useEditorStore().reset();
      void import("./pkgBatch").then((m) => m.usePkgBatchStore().reset());
      void import("./team").then((m) => m.useTeamStore().reset());
      await this.loadDir("");
      await this.loadVaultList();
      void this.refreshVcs();
      await useEditorStore().restoreSession();
      if (this.alwaysSelectOpened && useEditorStore().activePath) {
        void this.locatePath(useEditorStore().activePath, { flash: false });
      }
    },
    async create(path: string) {
      useHotReloadStore().dispose();
      const res = await api.createVault(path);
      this.root = res.root;
      this.opened = true;
      useNotesIndexStore().setNotes(res.notes as NoteIndex[]);
      this.dirCache = {};
      this.expanded = {};
      this.multiSelected = {};
      this.focusedTreePath = "";
      void import("../lib/localSuggest").then((m) => m.invalidateLocalSuggest());
      useEditorStore().reset();
      await this.loadDir("");
      await this.loadVaultList();
    },
    async close() {
      useHotReloadStore().dispose();
      await api.closeVault();
      this.opened = false;
      this.root = "";
      this.dirCache = {};
      this.expanded = {};
      this.multiSelected = {};
      this.focusedTreePath = "";
      void import("../lib/localSuggest").then((m) => m.invalidateLocalSuggest());
      // B6：离开工作区必须解除热部署接管，否则旧项目的进程 id 会被带着重启
      useRunConfigStore().reset();
      useEditorStore().reset();
      useUiStore().reset();
      void import("./pkgBatch").then((m) => m.usePkgBatchStore().reset());
      void import("./team").then((m) => m.useTeamStore().reset());
    },
    async forget(path: string) {
      await api.forgetVault(path);
      await this.loadVaultList();
    },
    toggleAlwaysSelect() {
      this.alwaysSelectOpened = !this.alwaysSelectOpened;
      saveTreePrefs({ alwaysSelectOpened: this.alwaysSelectOpened, compactDirs: this.compactDirs });
      if (this.alwaysSelectOpened && useEditorStore().activePath) {
        void this.locatePath(useEditorStore().activePath, { flash: true });
      }
    },
    toggleCompactDirs() {
      this.compactDirs = !this.compactDirs;
      saveTreePrefs({ alwaysSelectOpened: this.alwaysSelectOpened, compactDirs: this.compactDirs });
    },
    toggleMultiSelect(path: string) {
      if (this.multiSelected[path]) {
        delete this.multiSelected[path];
      } else {
        this.multiSelected[path] = true;
      }
    },
    clearMultiSelect() {
      if (Object.keys(this.multiSelected).length > 0) {
        this.multiSelected = {};
      }
    },
    /** 加载某目录一层（带缓存与冻结优化，避免整表浅拷贝导致已展开兄弟目录集体无效重渲染） */
    async loadDir(rel: string): Promise<FsEntry[]> {
      if (this.dirCache[rel]) return this.dirCache[rel];
      const raw = await api.listDir(rel || null);
      for (const item of raw) Object.freeze(item);
      const children = Object.freeze(raw) as unknown as FsEntry[];
      this.dirCache[rel] = children;
      if (this.compactDirs) {
        void this.prefetchSingleChain(rel, 0);
      }
      return children;
    },
    async refreshDir(rel: string) {
      const raw = await api.listDir(rel || null);
      for (const item of raw) Object.freeze(item);
      this.dirCache[rel] = Object.freeze(raw) as unknown as FsEntry[];
    },
    /** 预取单子目录链（最多 6 跳，使 src/main/java/com/... 首次展开即可合并成一行） */
    async prefetchSingleChain(rel: string, hop: number) {
      if (hop >= 6) return;
      const list = (this.dirCache[rel] ?? []).filter((e) => e.kind !== "graph");
      if (list.length !== 1 || !list[0].is_dir || BUILD_DIRS.has(list[0].name)) return;
      const childPath = list[0].path;
      if (!this.dirCache[childPath]) {
        try {
          await this.loadDir(childPath);
        } catch {
          return;
        }
      } else {
        await this.prefetchSingleChain(childPath, hop + 1);
      }
    },
    toggleExpand(rel: string) {
      const next = !this.expanded[rel];
      this.expanded[rel] = next;
      if (next) void this.loadDir(rel);
    },
    /** 紧凑目录链的一键展开/收起 */
    toggleChainExpand(chain: string[]) {
      if (!chain.length) return;
      const leaf = chain[chain.length - 1];
      const collapsing = !!this.expanded[leaf];
      for (const p of chain) {
        this.expanded[p] = !collapsing;
      }
      if (!collapsing) void this.loadDir(leaf);
    },
    /** 仿 IDEA：一键收起全部已展开目录 */
    collapseAll() {
      this.expanded = {};
    },
    /** 刷新根目录与所有已展开子目录 */
    async refreshTree() {
      const dirs = ["", ...Object.keys(this.expanded).filter((k) => this.expanded[k])];
      await Promise.all(dirs.map((d) => this.refreshDir(d).catch(() => undefined)));
      void this.refreshVcs();
    },
    /**
     * 仿 IDEA Select Opened File：并行拉取祖先目录链 → 逐级展开 → 滚动定位高亮目标节点
     */
    async locatePath(
      rawPath: string,
      opts: { openPanel?: boolean; flash?: boolean; expandSelf?: boolean } = {},
    ) {
      const path = rawPath.replace(/\\/g, "/").replace(/^\/+|\/+$/g, "");
      if (!path) return;
      if (opts.openPanel) {
        const ui = useUiStore();
        ui.leftTab = "code";
        ui.leftVisible = true;
      }
      const parts = path.split("/").filter(Boolean);
      const ancestors: string[] = [""];
      for (let i = 1; i < parts.length; i++) {
        ancestors.push(parts.slice(0, i).join("/"));
      }
      if (opts.expandSelf) ancestors.push(path);
      const missing = ancestors.filter((d) => !this.dirCache[d]);
      if (missing.length > 0) {
        await Promise.all(missing.map((d) => this.loadDir(d).catch(() => undefined)));
      }
      for (const d of ancestors) {
        if (d !== "") this.expanded[d] = true;
      }
      this.focusedTreePath = path;
      this.revealSeq++;
      if (opts.flash !== false) {
        this.flashTreePath = path;
        if (this._flashTimer) clearTimeout(this._flashTimer);
        this._flashTimer = setTimeout(() => {
          if (this.flashTreePath === path) this.flashTreePath = "";
        }, 900);
      }
    },
    /** 生成原生绝对路径并写入剪贴板（无需额外 IPC 往返） */
    async copyPathToClipboard(relPath: string, absolute: boolean) {
      const rel = relPath.replace(/\\/g, "/").replace(/^\/+/, "");
      if (!absolute) {
        await navigator.clipboard.writeText(rel);
        return;
      }
      const sep = this.root.includes("\\") ? "\\" : "/";
      const base = this.root.replace(/[\\/]+$/, "");
      const nativeRel = sep === "\\" ? rel.replace(/\//g, "\\") : rel;
      await navigator.clipboard.writeText(nativeRel ? `${base}${sep}${nativeRel}` : base);
    },
    /** 新建笔记（支持模板内容），并打开 */
    async newNote(folder: string | null, title: string, content = "") {
      const rel = await api.createNote(folder, title, content || "");
      await this.refreshParents(rel);
      await useEditorStore().openNote(rel);
      return rel;
    },
    async refreshParents(rel: string) {
      await this.refreshDirs([rel]);
    },
    /** 批量按去重后的已缓存祖先目录刷新（防大量文件变更时重复刷同一祖先目录） */
    async refreshDirs(rels: string[]) {
      const dirs = new Set<string>();
      for (const rel of rels) {
        const parts = rel.split("/");
        for (let i = parts.length - 1; i >= 0; i--) {
          const dir = parts.slice(0, i).join("/");
          if (this.dirCache[dir] !== undefined) dirs.add(dir);
        }
      }
      if (!dirs.size) return;
      await Promise.all([...dirs].map((d) => this.refreshDir(d).catch(() => undefined)));
    },
    /** 新建画布（.canvas JSON 文件）并打开画布视图 */
    async newCanvas(folder: string | null, name = t("cv.newCanvasName")) {
      const prefix = folder ? `${folder}/` : "";
      let rel = `${prefix}${name}.canvas`;
      let i = 2;
      while (await api.pathExists(rel)) {
        rel = `${prefix}${name} ${i++}.canvas`;
      }
      await api.writeTextFile(rel, '{"nodes":[],"edges":[]}');
      await this.refreshParents(rel);
      const ui = useUiStore();
      ui.canvasPath = rel;
      ui.view = "canvas";
      return rel;
    },
  },
});
