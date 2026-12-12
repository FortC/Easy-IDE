// Tauri IPC 类型化封装：前端唯一的后端入口
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AgentMessage,
  AiCliStatus,
  AiEnvHints,
  AppSettings,
  Backlink,
  BuildTarget,
  ProjectModel,
  Recipe,
  RecipeInput,
  RecipeRunResponse,
  RecipeStatus,
  SessionDoc,
  SessionMeta,
  ToolInfo,
  CodeFileHit,
  CodeSymbol,
  CommitInfo,
  DepNode,
  DocEntry,
  DocsClassifyProgress,
  DocsScanResult,
  DocsSettingsPatch,
  FsEntry,
  VcsStatus,
  McpServerConfig,
  ModuleTree,
  NoteIndex,
  OpenVaultResult,
  LocalLlmProbe,
  PomDep,
  PomModuleNode,
  PkgBaselines,
  PkgBatch,
  PkgHistoryItem,
  PkgResult,
  ResolveResult,
  RunConfig,
  RunConfigExecResult,
  RunConfigsPayload,
  RunMode,
  WorkspaceMavenModule,
  JdkItem,
  JRebelInfo,
  SavedActionWire,
  SymbolHit,
  TagCount,
  TeamRunDoc,
  TeamTaskDoneEvent,
  TeamTaskLogEvent,
  TextHit,
  VaultChangedPayload,
  VaultEntry,
} from "../types";

export const api = {
  // ---- vault ----
  listVaults: () => invoke<VaultEntry[]>("list_vaults"),
  openVault: (path: string) => invoke<OpenVaultResult>("open_vault", { path }),
  createVault: (path: string) => invoke<OpenVaultResult>("create_vault", { path }),
  closeVault: () => invoke<void>("close_vault"),
  forgetVault: (path: string) => invoke<void>("forget_vault", { path }),

  // ---- 文件 ----
  readTextFile: (path: string) => invoke<string>("read_text_file", { path }),
  writeTextFile: (path: string, content: string) =>
    invoke<void>("write_text_file", { path, content }),
  pathExists: (path: string) => invoke<boolean>("path_exists", { path }),
  listDir: (path: string | null) => invoke<FsEntry[]>("list_dir", { path }),
  createNote: (folder: string | null, title: string, content?: string) =>
    invoke<string>("create_note", { folder, title, content: content ?? null }),
  createFolder: (parent: string | null, name: string) =>
    invoke<string>("create_folder", { parent, name }),
  renamePath: (path: string, newName: string) =>
    invoke<string>("rename_path", { path, newName }),
  deletePath: (path: string) => invoke<void>("delete_path", { path }),
  revealInExplorer: (path?: string | null) =>
    invoke<void>("reveal_in_explorer", { path: path ?? null }),
  saveImage: (data: number[], ext: string) => invoke<string>("save_image", { data, ext }),
  writeExternal: (path: string, content: string) =>
    invoke<void>("write_external", { path, content }),

  // ---- 搜索 ----
  searchFiles: (query: string) =>
    invoke<{ path: string; title: string; aliases: string[] }[]>("search_files", { query }),
  searchContent: (query: string) =>
    invoke<{ path: string; title: string; line_no: number; text: string }[]>(
      "search_content",
      { query },
    ),
  searchByTag: (tag: string) =>
    invoke<{ path: string; title: string; aliases: string[] }[]>("search_by_tag", { tag }),

  // ---- 代码索引（检索中心四模式） ----
  codeSymbolSearch: (query: string, kinds: string[] | null, limit: number | null = null) =>
    invoke<SymbolHit[]>("code_symbol_search", { query, kinds, limit }),
  codeFileSymbols: (path: string) => invoke<CodeSymbol[]>("code_file_symbols", { path }),
  codeFileSearch: (query: string, limit: number | null = null) =>
    invoke<CodeFileHit[]>("code_file_search", { query, limit }),
  codeTextSearch: (
    query: string,
    caseSensitive: boolean | null = null,
    maxResults: number | null = null,
  ) => invoke<TextHit[]>("code_text_search", { query, caseSensitive, maxResults }),

  // ---- 文档中心（P2） ----
  docsScan: () => invoke<DocsScanResult>("docs_scan"),
  docsMove: (paths: string[], category: string) =>
    invoke<[string, string][]>("docs_move", { paths, category }),
  docsIgnore: (paths: string[]) => invoke<void>("docs_ignore", { paths }),
  docsUnignore: (path: string | null) => invoke<void>("docs_unignore", { path }),
  docsZip: (entries: [string, string][]) => invoke<string>("docs_zip", { entries }),
  docsGenerateAgents: () => invoke<string>("docs_generate_agents"),
  docsUpdateSettings: (settings: DocsSettingsPatch) =>
    invoke<void>("docs_update_settings", { settings }),
  docsSetMapping: (mapping: Record<string, string>) =>
    invoke<void>("docs_set_mapping", { mapping }),
  docsAiClassify: (paths: string[]) => invoke<number>("docs_ai_classify", { paths }),
  docsQuickOp: (path: string, op: string) => invoke<string>("docs_quick_op", { path, op }),

  // ---- AI Agent（P3） ----
  aiCodePredict: (filePath: string, prefix: string, suffix: string, language?: string | null) =>
    invoke<string>("ai_code_predict", { filePath, prefix, suffix, language: language ?? null }),
  aiListModels: (provider: string, baseUrl: string, apiKey: string) =>
    invoke<string[]>("ai_list_models", { provider, baseUrl, apiKey }),
  aiEnvHints: () => invoke<AiEnvHints>("ai_env_hints"),
  aiCliDetect: () => invoke<AiCliStatus[]>("ai_cli_detect"),
  agentChatStream: (messages: AgentMessage[], system: string) =>
    invoke<number>("agent_chat_stream", { messages, system }),
  agentCancel: (id: number) => invoke<void>("agent_cancel", { id }),
  // B1：回传 { id, pid } —— pid 让 UI 启动后立刻能显示「已启动 PID xxxx」
  agentRunCommand: (command: string) =>
    invoke<{ id: number; pid: number }>("agent_run_command", { command }),
  agentKillCommand: (id: number) => invoke<void>("agent_kill_command", { id }),
  agentListRunning: () =>
    invoke<{ id: number; pid: number; alive: boolean }[]>("agent_list_running"),
  // ---- 多 Agent 团队调度（T3 Code 风格多 CLI 并发/串行编排）----
  teamRunsList: () => invoke<TeamRunDoc[]>("team_runs_list"),
  teamRunsSave: (runs: TeamRunDoc[]) => invoke<void>("team_runs_save", { runs }),
  teamPreviewCommand: (cliId: string) => invoke<string>("team_preview_command", { cliId }),
  teamRunWorker: (args: {
    teamId: string;
    taskId: string;
    cliId: string;
    prompt: string;
    role: string;
    contextSummary?: string | null;
    expectedCommand?: string;
    expectedRoot?: string;
  }) =>
    invoke<{ run_id: number; command: string }>("team_run_worker", {
      teamId: args.teamId,
      taskId: args.taskId,
      cliId: args.cliId,
      prompt: args.prompt,
      role: args.role,
      contextSummary: args.contextSummary ?? null,
      expectedCommand: args.expectedCommand,
      expectedRoot: args.expectedRoot,
    }),
  teamKillWorker: (runId: number) => invoke<void>("team_kill_worker", { runId }),
  onTeamTaskLog: (cb: (e: TeamTaskLogEvent) => void): Promise<UnlistenFn> =>
    listen<TeamTaskLogEvent>("team-task-log", (ev) => cb(ev.payload)),
  onTeamTaskDone: (cb: (e: TeamTaskDoneEvent) => void): Promise<UnlistenFn> =>
    listen<TeamTaskDoneEvent>("team-task-done", (ev) => cb(ev.payload)),
  agentSessionsList: () => invoke<SessionMeta[]>("agent_sessions_list"),
  agentSessionLoad: (id: string) => invoke<SessionDoc>("agent_session_load", { id }),
  agentSessionSave: (session: SessionDoc) => invoke<void>("agent_session_save", { session }),
  agentSessionDelete: (id: string) => invoke<void>("agent_session_delete", { id }),
  toolchainDetect: (kind: string, prefer?: string | null) =>
    invoke<ToolInfo>("toolchain_detect", { kind, prefer: prefer ?? null }),
  diffPreview: (path: string, newContent: string) =>
    invoke<string>("diff_preview", { path, newContent }),

  // ---- V2：项目模型与命令配方 ----
  projectDetect: () => invoke<ProjectModel>("project_detect"),
  recipeList: () => invoke<Recipe[]>("recipe_list"),
  recipeGet: (action: string, variant?: string) =>
    invoke<Recipe | null>("recipe_get", { action, variant: variant ?? "" }),
  recipeSave: (input: RecipeInput) => invoke<Recipe>("recipe_save", { input }),
  recipeDelete: (action: string, variant?: string) =>
    invoke<void>("recipe_delete", { action, variant: variant ?? "" }),
  recipeCheck: () => invoke<RecipeStatus[]>("recipe_check"),
  recipeRun: (action: string, variant?: string) =>
    invoke<RecipeRunResponse>("recipe_run", { action, variant: variant ?? "" }),
  recipeTrust: (action: string, variant: string, trusted: boolean) =>
    invoke<void>("recipe_trust", { action, variant, trusted }),
  recipeRecordUsage: (action: string, variant: string, code: number | null, durationMs: number) =>
    invoke<void>("recipe_record_usage", { action, variant, code, durationMs }),

  // ---- 保存的动作按钮（B5.2，存 .easyide/actions.json）----
  savedActionsList: () => invoke<SavedActionWire[]>("saved_actions_list"),
  savedActionsSave: (actions: SavedActionWire[]) =>
    invoke<void>("saved_actions_save", { actions }),
  savedActionRun: (command: string, background: boolean) =>
    invoke<{ id: number; pid: number }>("saved_action_run", { command, background }),

  // ---- 仿 IDEA 运行/调试配置与 JRebel 热部署 ----
  runConfigsList: () => invoke<RunConfigsPayload>("run_configs_list"),
  runConfigsSave: (configs: RunConfig[], selectedId?: string | null) =>
    invoke<void>("run_configs_save", { configs, selectedId: selectedId ?? null }),
  runConfigsImportIdea: () => invoke<RunConfig[]>("run_configs_import_idea"),
  runConfigsScanModules: () => invoke<WorkspaceMavenModule[]>("run_configs_scan_modules"),
  runConfigEnsureRebelXml: (
    workingDir?: string | null,
    toResources = true,
    resolveWorkspace = true,
  ) =>
    invoke<string>("run_config_ensure_rebel_xml", {
      workingDir: workingDir ?? null,
      toResources,
      resolveWorkspace,
    }),
  runConfigExecute: (id: string, mode: RunMode) =>
    invoke<RunConfigExecResult>("run_config_execute", { id, mode }),
  toolchainListJdks: () => invoke<JdkItem[]>("toolchain_list_jdks"),
  toolchainDetectJRebel: (prefer?: string | null) =>
    invoke<JRebelInfo>("toolchain_detect_jrebel", { prefer: prefer ?? null }),

  // ---- 文件树右键构建命令（按项目结构探测 Maven / Gradle / npm）----
  buildDetect: (path: string | null) =>
    invoke<BuildTarget[]>("build_detect", { path: path ?? null }),
  buildGoalRun: (args: { kind: string; dir: string; goal: string; custom: boolean }) =>
    invoke<{ id: number; pid: number; command: string }>("build_goal_run", { args }),
  onAgentDelta: (cb: (e: { id: number; text: string }) => void): Promise<UnlistenFn> =>
    listen<{ id: number; text: string }>("agent-delta", (ev) => cb(ev.payload)),
  onAgentThinking: (cb: (e: { id: number; text: string }) => void): Promise<UnlistenFn> =>
    listen<{ id: number; text: string }>("agent-thinking", (ev) => cb(ev.payload)),
  onAgentDone: (cb: (e: { id: number; text: string }) => void): Promise<UnlistenFn> =>
    listen<{ id: number; text: string }>("agent-done", (ev) => cb(ev.payload)),
  onAgentError: (cb: (e: { id: number; error: string } | { id: number; text: string; error?: string }) => void): Promise<UnlistenFn> =>
    listen<{ id: number; error: string }>("agent-error", (ev) => cb(ev.payload)),
  onConsoleOutput: (cb: (e: { id: number; line: string; stderr: boolean }) => void): Promise<UnlistenFn> =>
    listen<{ id: number; line: string; stderr: boolean }>("console-output", (ev) => cb(ev.payload)),
  onConsoleOutputBatch: (
    cb: (e: { id: number; line: string; stderr: boolean }[]) => void,
  ): Promise<UnlistenFn> =>
    listen<{ id: number; line: string; stderr: boolean }[]>("console-output-batch", (ev) =>
      cb(ev.payload),
    ),
  onConsoleExit: (cb: (e: { id: number; code: number | null }) => void): Promise<UnlistenFn> =>
    listen<{ id: number; code: number | null }>("console-exit", (ev) => cb(ev.payload)),
  onWorkspaceIndexed: (cb: () => void): Promise<UnlistenFn> =>
    listen("workspace-indexed", () => cb()),

  // ---- 交互终端（PTY） ----
  terminalCreate: (cols: number, rows: number) =>
    invoke<number>("terminal_create", { cols, rows }),
  terminalWrite: (id: number, data: string) =>
    invoke<void>("terminal_write", { id, data }),
  terminalResize: (id: number, cols: number, rows: number) =>
    invoke<void>("terminal_resize", { id, cols, rows }),
  terminalKill: (id: number) => invoke<void>("terminal_kill", { id }),
  onTerminalOut: (cb: (e: { id: number; data: string }) => void): Promise<UnlistenFn> =>
    listen<{ id: number; data: string }>("terminal-out", (ev) => cb(ev.payload)),
  onTerminalExit: (cb: (e: { id: number; code: number | null }) => void): Promise<UnlistenFn> =>
    listen<{ id: number; code: number | null }>("terminal-exit", (ev) => cb(ev.payload)),

  // ---- P4 内置工具 ----
  vcsStatus: (kind?: string | null) => invoke<VcsStatus>("vcs_status", { kind: kind ?? null }),
  vcsDiff: (path: string, kind?: string | null) =>
    invoke<string>("vcs_diff", { kind: kind ?? null, path }),
  vcsLog: (limit?: number, kind?: string | null) =>
    invoke<CommitInfo[]>("vcs_log", { kind: kind ?? null, limit: limit ?? null }),
  vcsTags: (kind?: string | null) => invoke<string[]>("vcs_tags", { kind: kind ?? null }),
  vcsBranches: (kind?: string | null) => invoke<string[]>("vcs_branches", { kind: kind ?? null }),
  vcsExecAction: (
    action: string,
    paths: string[] = [],
    message?: string | null,
    branch?: string | null,
    kind?: string | null,
  ) =>
    invoke<{
      command: string;
      output: string;
      summary: string;
      files: { status: string; path: string }[];
      file_count: number;
      conflicts: number;
      revision?: string;
      duration_ms: number;
    }>("vcs_exec_action", {
      action,
      paths,
      message: message ?? null,
      branch: branch ?? null,
      kind: kind ?? null,
    }),
  toolchainRefresh: () => invoke<void>("toolchain_refresh"),
  /** B7-B 档：探测本地模型端点，返回可达性与可用模型列表 */
  localLlmProbe: (base?: string | null) =>
    invoke<LocalLlmProbe>("local_llm_probe", { base: base ?? null }),
  mavenDepTree: (module?: string | null) =>
    invoke<ModuleTree[]>("maven_dep_tree", { module: module ?? null }),
  /** B4：离线模块结构树（沿 <modules> 递归解析 pom.xml，不依赖 mvn） */
  mavenModuleTree: () => invoke<PomModuleNode[]>("maven_module_tree"),
  /** B4：离线模块依赖明细（版本可由 dependencyManagement 补全） */
  mavenModuleDeps: (module?: string | null) =>
    invoke<PomDep[]>("maven_module_deps", { module: module ?? null }),
  mavenApplyExclusion: (depGroup: string, depArtifact: string, exclGroup: string, exclArtifact: string, module?: string | null) =>
    invoke<string>("maven_apply_exclusion", { depGroup, depArtifact, exclGroup, exclArtifact, module: module ?? null }),
  pkgBaselines: () => invoke<PkgBaselines>("pkg_baselines"),
  pkgBuild: (baseline: string, template: string) =>
    invoke<PkgResult>("pkg_build", { baseline, template }),
  pkgHistory: () => invoke<PkgHistoryItem[]>("pkg_history"),
  pkgBatchesList: () => invoke<PkgBatch[]>("pkg_batches_list"),
  pkgBatchesSave: (batches: PkgBatch[]) => invoke<void>("pkg_batches_save", { batches }),
  pkgBuildFiles: (paths: string[], template: string, batchName?: string | null, includeRaw = true) =>
    invoke<PkgResult>("pkg_build_files", {
      paths,
      template,
      batchName: batchName ?? null,
      includeRaw,
    }),
  onDocsClassifyProgress: (cb: (p: DocsClassifyProgress) => void): Promise<UnlistenFn> =>
    listen<DocsClassifyProgress>("docs-classify-progress", (e) => cb(e.payload)),

  // ---- 索引 ----
  rebuildIndex: () => invoke<NoteIndex[]>("rebuild_index"),
  getAllNotes: () => invoke<NoteIndex[]>("get_all_notes"),
  getTags: () => invoke<TagCount[]>("get_tags"),
  getBacklinks: (path: string) => invoke<Backlink[]>("get_backlinks", { path }),
  resolveLink: (target: string) => invoke<ResolveResult>("resolve_link", { target }),

  // ---- 设置 ----
  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) => invoke<void>("save_settings", { settings }),
  getConfigDirs: () =>
    invoke<{ config_dir: string; snippets_dir: string }>("get_config_dirs"),
  getVaultRoot: () => invoke<string>("get_vault_root"),

  // ---- CSS 片段 ----
  snippetFiles: () => invoke<string[]>("snippet_files"),
  readSnippetFile: (name: string) => invoke<string>("read_snippet_file", { name }),
  createSnippetFile: (name: string) => invoke<void>("create_snippet_file", { name }),
  deleteSnippetFile: (name: string) => invoke<void>("delete_snippet_file", { name }),

  // ---- MCP ----
  mcpTest: (config: McpServerConfig) =>
    invoke<{
      ok: boolean;
      server_name: string;
      tools: { name: string; description: string }[];
      error: string;
    }>("mcp_test", { config }),
  mcpSync: () =>
    invoke<{
      uploaded: string[];
      downloaded: string[];
      skipped: string[];
      errors: string[];
      remote_files: number;
      local_files: number;
    }>("mcp_sync"),

  // ---- AI ----
  aiChat: (prompt: string, system?: string | null) =>
    invoke<string>("ai_chat", { prompt, system: system ?? null }),

  // ---- 导入 / 剪贴板粘贴 ----
  importFiles: (paths: string[], folder: string | null) =>
    invoke<string[]>("import_files", { paths, folder }),
  pasteClipboardFiles: (folder?: string | null) =>
    invoke<string[]>("paste_clipboard_files", { folder: folder ?? null }),
  readExternalBinary: (path: string) => invoke<number[]>("read_external_binary", { path }),
  listAllFilesWithMtime: () =>
    invoke<{ path: string; mtime: number; kind: string }[]>(
      "list_all_files_with_mtime",
    ),
  duplicateFile: (path: string) => invoke<string>("duplicate_file", { path }),
  deleteFiles: (paths: string[]) => invoke<string[]>("delete_files", { paths }),

  // ---- 系统级打开（右键菜单/双击文件） ----
  getPendingFile: () => invoke<string | null>("get_pending_file"),
  openPathFromOs: (path: string) =>
    invoke<{ root: string; notes: NoteIndex[]; rel: string; origin_abs: string | null }>(
      "open_path_from_os",
      { path },
    ),
  openAsTemp: (path: string) =>
    invoke<{ root: string; notes: NoteIndex[]; rel: string; origin_abs: string | null }>(
      "open_as_temp",
      { path },
    ),
  /** 临时文件保存回写：返回是否确实回写了原始文件（false = 非临时打开，无映射） */
  saveTempBack: (path: string, content: string) =>
    invoke<boolean>("save_temp_back", { path, content }),
  registerContextMenu: (exts?: string[] | null) =>
    invoke<void>("register_context_menu", { exts: exts ?? null }),
  unregisterContextMenu: () => invoke<void>("unregister_context_menu"),
  getFileAssocStatus: () =>
    invoke<{ ext: string; registered: boolean; is_default: boolean }[]>("get_file_assoc_status"),
  openDefaultAppsSettings: () => invoke<void>("open_default_apps_settings"),
  onOsOpenFile: (handler: (path: string) => void): Promise<UnlistenFn> =>
    listen<string>("os-open-file", (e) => handler(e.payload)),

  // ---- 事件 ----
  onVaultChanged: (handler: (payload: VaultChangedPayload) => void): Promise<UnlistenFn> =>
    listen<VaultChangedPayload>("vault-changed", (e) => handler(e.payload)),
  onMcpSyncProgress: (
    handler: (payload: { message: string; done: number; total: number }) => void,
  ): Promise<UnlistenFn> =>
    listen<{ message: string; done: number; total: number }>("mcp-sync-progress", (e) =>
      handler(e.payload),
    ),
  onMcpSyncDone: (
    handler: (payload: {
      uploaded: string[];
      downloaded: string[];
      errors: string[];
      remote_files: number;
      local_files: number;
    }) => void,
  ): Promise<UnlistenFn> =>
    listen<{
      uploaded: string[];
      downloaded: string[];
      errors: string[];
      remote_files: number;
      local_files: number;
    }>("mcp-sync-done", (e) => handler(e.payload)),
  onMcpSyncError: (handler: (error: string) => void): Promise<UnlistenFn> =>
    listen<string>("mcp-sync-error", (e) => handler(e.payload)),
};

/** vault 内资源 → emdasset URL（Rust 端校验只读 vault 内文件） */
export function assetUrl(relPath: string): string {
  return `emdasset://vault/${encodeURIComponent(relPath)}`;
}
