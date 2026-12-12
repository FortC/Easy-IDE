/**
 * AI Agent Harness 引擎（按需动态加载，零首屏 JS 占用）：
 * - 跨工具 Skill 探测/加载（项目 / Claude / Codex / WorkBuddy / Cursor / Gemini / Agents / OpenCode）
 * - 渐进式上下文披露 + 自动旧观察折叠 + 手动 `/compact` 长轮次摘要
 * - 增强工具集：分页 `read_file`、精准补丁 `edit_file`、`find_files`、`load_skill`、`read_skill_file` 等
 * - 多模态图片前端压缩（Canvas 限宽 1600px，控制体积与内存占用）
 */
import { invoke } from "@tauri-apps/api/core";
import { api } from "../ipc/tauri";
import type {
  AgentImage,
  AgentMessage,
  AgentRunOptions,
  AiCliStatus,
  SkillDetail,
  SkillMeta,
} from "../types";
import type { ChatItem, useAgentStore } from "../stores/agent";
import { useConsoleStore } from "../stores/console";
import { useUiStore } from "../stores/ui";
import { useVaultStore } from "../stores/vault";
import { useEditorStore } from "../stores/editor";

type AgentStore = ReturnType<typeof useAgentStore>;

const MAX_LOOP = 30;

/** 本机可用 AI CLI 短期缓存（30s TTL） */
let cliCache: { at: number; list: AiCliStatus[] } | null = null;
async function getCachedClis(): Promise<AiCliStatus[]> {
  if (cliCache && Date.now() - cliCache.at < 30_000) return cliCache.list;
  try {
    const list = await api.aiCliDetect();
    cliCache = { at: Date.now(), list };
    return list;
  } catch {
    return [];
  }
}

/** 本机 + 项目 Skill 元数据短期缓存（20s TTL，随工作区切换自动失效） */
let skillCache: { root: string; at: number; list: SkillMeta[] } | null = null;
/** 已加载过的 Skill 目录索引（供 read_skill_file 按技能名反查目录） */
const loadedSkillDirs = new Map<string, string>();

export async function listSkills(force = false): Promise<SkillMeta[]> {
  const root = useVaultStore().root || "";
  if (!force && skillCache && skillCache.root === root && Date.now() - skillCache.at < 20_000) {
    return skillCache.list;
  }
  try {
    const list = await invoke<SkillMeta[]>("skills_list");
    skillCache = { root, at: Date.now(), list };
    for (const s of list) {
      loadedSkillDirs.set(s.id.toLowerCase(), s.dir);
      loadedSkillDirs.set(s.name.toLowerCase(), s.dir);
    }
    return list;
  } catch {
    return [];
  }
}

export async function readSkill(path: string): Promise<SkillDetail> {
  const detail = await invoke<SkillDetail>("skill_read", { path });
  loadedSkillDirs.set(detail.meta.id.toLowerCase(), detail.meta.dir);
  loadedSkillDirs.set(detail.meta.name.toLowerCase(), detail.meta.dir);
  return detail;
}

export async function readSkillResource(skillDir: string, relPath: string): Promise<string> {
  return invoke<string>("skill_read_resource", { skillDir, relPath });
}

const LONG_LIVED_TOKENS = [
  "spring-boot:run",
  "spring-boot:devtools",
  "boot:run",
  "tomcat:run",
  "tomcat7:run",
  "jetty:run",
  "quarkus:dev",
  "bootRun",
  "npm run dev",
  "pnpm dev",
  "yarn dev",
  "vite",
  "webpack serve",
  "ng serve",
  "next dev",
  "nuxt dev",
  "uvicorn",
  "flask run",
  "manage.py runserver",
  "nodemon",
  "cargo watch",
];

const ONE_SHOT_TOKENS = ["vite build", "next build", "ng build", "flask build"];

/** 判断一条命令是否是「启动后长期运行」的服务 */
export function isLongLived(command: string): boolean {
  const c = command.toLowerCase();
  if (ONE_SHOT_TOKENS.some((t) => c.includes(t))) return false;
  return LONG_LIVED_TOKENS.some((t) => c.includes(t.toLowerCase()));
}

/** 就绪检测正则表 */
const READY_PATTERNS = [
  "Started\\s+\\w+.*in\\s+[\\d.]+\\s*seconds",
  "Tomcat started on port",
  "ready in \\d+",
  "Local:\\s+http",
  "Network:\\s+http",
  "compiled successfully",
  "webpack compiled",
  "vite v\\d+.*ready",
  "Uvicorn running on",
  "Running on http",
  "Development Server is ready",
  "Started .* on port \\d+",
  "listening on port \\d+",
];

export function matchReadyPattern(command: string): string | undefined {
  return READY_PATTERNS.find((pattern) => {
    if (/port|端口/i.test(command) || pattern.includes("seconds") || pattern.includes("Local:")) {
      return true;
    }
    return /vite|dev|run|serve|start/i.test(command);
  });
}

/** 构造单轮用户输入载荷：解析显式附件 + 行内 `/skill` 触发，分离用户气泡展示文案与模型完整提示 */
export async function buildTurnInput(
  userText: string,
  opts: AgentRunOptions | undefined,
  ctxSelection: { name: string; path: string; text: string; from: number; to: number } | null,
): Promise<{
  display: string;
  llmContent: string;
  images: AgentImage[];
  badges: { kind: "skill" | "file"; label: string; sub?: string }[];
}> {
  const trimmed = userText.trim();
  const badges: { kind: "skill" | "file"; label: string; sub?: string }[] = [];
  const sections: string[] = [];

  // 1) 合并用户通过弹窗选择的 Skill 与正文中直接输入的 `/skill-id`
  const pickedSkills: SkillMeta[] = [...(opts?.skills ?? [])];
  const pickedIds = new Set(pickedSkills.map((s) => s.id.toLowerCase()));
  const inlineSlashMatches = [...trimmed.matchAll(/(?:^|\s)\/([a-zA-Z0-9_\-:.]+)/g)];
  if (inlineSlashMatches.length > 0) {
    const catalog = await listSkills();
    const byId = new Map(catalog.map((s) => [s.id.toLowerCase(), s]));
    for (const m of inlineSlashMatches) {
      const hit = byId.get(m[1].toLowerCase());
      if (hit && !pickedIds.has(hit.id.toLowerCase())) {
        pickedSkills.push(hit);
        pickedIds.add(hit.id.toLowerCase());
      }
    }
  }

  // 加载已引用 Skill 正文与附属资源清单
  for (const s of pickedSkills) {
    badges.push({ kind: "skill", label: `/${s.id}`, sub: s.source });
    try {
      const detail = await readSkill(s.path);
      const resHint = detail.resources.length
        ? `\n\n[技能目录附属文件，可按需调用 read_skill_file(skill="${detail.meta.id}", file="...") 读取]\n` +
          detail.resources.map((r) => `- ${r}`).join("\n")
        : "";
      sections.push(
        `<skill name="${detail.meta.id}" source="${detail.meta.source}" dir="${detail.meta.dir}">\n` +
          `${detail.content}${resHint}\n</skill>`,
      );
    } catch (e) {
      sections.push(`[引用技能 /${s.id} 读取失败：${String(e)}]`);
    }
  }

  // 2) 读取已附加文件/笔记/目录上下文（支持工作区路径、目录列表与拖入外部文本文件）
  for (const f of opts?.files ?? []) {
    const label = f.isDir ? `${f.name}/` : f.name;
    badges.push({ kind: "file", label, sub: f.path });
    try {
      if (f.isDir) {
        const entries = await api.listDir(f.path);
        const listing =
          entries
            .slice(0, 120)
            .map((e) => `${e.is_dir ? "[目录]" : "[文件]"} ${e.path}`)
            .join("\n") || "（空目录）";
        sections.push(
          `<attached_dir path="${f.path}" count="${entries.length}">\n${listing}\n</attached_dir>`,
        );
      } else {
        const raw =
          f.content !== undefined ? f.content : await api.readTextFile(f.path);
        const lines = raw.split(/\r?\n/);
        const numbered = formatNumberedLines(lines, 1, Math.min(lines.length, 320), 16_000);
        const tag = f.kind === "note" || f.path.toLowerCase().endsWith(".md") ? "attached_note" : "attached_file";
        sections.push(
          `<${tag} path="${f.path}" total_lines="${lines.length}">\n${numbered}\n</${tag}>`,
        );
      }
    } catch (e) {
      sections.push(`[附加项 ${f.path} 读取失败：${String(e)}]`);
    }
  }

  // 3) 编辑器代码选区上下文
  if (ctxSelection) {
    badges.push({
      kind: "file",
      label: `${ctxSelection.name} L${ctxSelection.from + 1}-${ctxSelection.to + 1}`,
      sub: ctxSelection.path,
    });
    sections.push(
      `[选区上下文] 文件：${ctxSelection.path}（第 ${ctxSelection.from + 1}-${ctxSelection.to + 1} 行）\n\`\`\`\n${ctxSelection.text}\n\`\`\``,
    );
  }

  const images = (opts?.images ?? []).slice(0, 4);
  const bodyPrompt =
    trimmed || (images.length > 0 ? "请分析附带的图片内容。" : "请按已引用的技能与上下文执行。");
  const llmContent =
    sections.length > 0 ? `${sections.join("\n\n")}\n\n用户指令：\n${bodyPrompt}` : bodyPrompt;

  return {
    display: trimmed,
    llmContent,
    images,
    badges,
  };
}

/** 系统提示词：Harness 工具协议 + 渐进式 Skill 目录 + 可用 CLI + AGENTS.md + 项目记忆 */
export async function buildAgentSystemPrompt(): Promise<string> {
  const vault = useVaultStore();
  const editor = useEditorStore();
  let rules = "";
  try {
    rules = await api.readTextFile("AGENTS.md");
  } catch {
    /* 无 AGENTS.md 时跳过 */
  }
  let memoryBlock = "";
  try {
    const rawMem = await api.readTextFile(".easyide/memories.json");
    const parsed = JSON.parse(rawMem);
    if (Array.isArray(parsed) && parsed.length > 0) {
      const lines = parsed
        .filter((m) => m && typeof m.text === "string" && m.text.trim())
        .map((m) => `- ${m.text.trim()}`);
      if (lines.length > 0) {
        memoryBlock = `\n\n# 项目持久化记忆（来自 .easyide/memories.json）\n${lines.join("\n")}`;
      }
    }
  } catch {
    /* 无记忆文件时跳过 */
  }

  const [clis, skills] = await Promise.all([getCachedClis(), listSkills()]);
  const readyClis = clis.filter((c) => c.found);
  const cliBlock = readyClis.length
    ? `\n\n# 本机已就绪的多 Agent CLI 引擎（供 create_team 选用）\n` +
      readyClis.map((c) => `- ${c.id}（${c.name}）[已安装]`).join("\n") +
      `\n- builtin-api（内置 AI 接口）[可用]`
    : `\n\n# 可用团队引擎（供 create_team 选用）\n- builtin-api（内置 AI 接口）[可用]`;

  // 渐进式 Skill 目录（仅注入名称、来源与短摘要，保持低 Token 占用；需要时调用 load_skill 读取全文）
  const skillBlock = skills.length
    ? `\n\n# 可用技能库（共 ${skills.length} 项；用户以 /名称 触发或任务匹配时调用 load_skill 按需加载）\n` +
      skills
        .slice(0, 45)
        .map((s) => {
          const short = s.description.length > 72 ? s.description.slice(0, 72) + "…" : s.description;
          return `- /${s.id} [${s.source}]${short ? `：${short}` : ""}`;
        })
        .join("\n") +
      (skills.length > 45 ? `\n…（其余 ${skills.length - 45} 项可按名称直接 load_skill）` : "")
    : "";

  const activeFileLine = editor.activePath ? `当前打开文件：${editor.activePath}。` : "";
  const rulesBlock = rules.trim()
    ? `\n\n# 项目 AI 协作规则（来自项目 AGENTS.md）\n${rules.trim()}`
    : "";

  return `你是 EasyIDE 内置的 Pi 风格自主编程与任务 Harness Agent，支持长轮次多步执行、跨工具 Skill 调用、代码编辑、命令验证与多模态识图。
工作区：${vault.root || "(未打开)"}。${activeFileLine}

# 可用工具
需要调用工具时，回复中输出且仅输出一个 JSON 代码块（不要混杂其它正文）：
\`\`\`json
{"tool": "<工具名>", "args": {...}, "thought": "一句话说明当前步骤目的"}
\`\`\`
工具清单：
- read_file：{ "path": "相对路径", "start_line": 1, "end_line": 220 } —— 带行号分页读取工作区文件（大文件请用 start_line/end_line 分段读取）
- edit_file：{ "path": "相对路径", "target": "原文精确连续片段", "replacement": "替换后的新片段", "replace_all": false, "description": "一句话说明改动" } —— 精准局部修改已有文件（优先使用，比 write_file 省 Token 且更安全，用户会看到 diff 预览并确认）
- write_file：{ "path": "相对路径", "content": "完整文件内容", "description": "一句话说明改动" } —— 新建文件或整文件重写（需用户 diff 确认）
- list_dir：{ "path": "相对路径或空字符串" } —— 列目录
- find_files：{ "query": "文件名关键字" } —— 按文件名模糊查找工作区文件
- search_text：{ "query": "关键字" } —— 全文搜索代码与文档
- search_symbols：{ "query": "类/方法/函数名" } —— 搜索代码符号定义
- load_skill：{ "name": "技能名(不含斜杠)" } —— 按需加载本机/项目 Skill 全文与附属文件列表（若技能内部还引用了子技能，继续 load_skill 链式执行）
- read_skill_file：{ "skill": "技能名", "file": "技能目录内相对路径" } —— 读取 Skill 附带的 references/templates/scripts 等文件
- run_command：{ "command": "命令行" } —— 在项目根执行命令（mvn/java/npm/git/svn/python 等，需用户确认）
- create_team：{ "title": "团队名", "goal": "总目标", "mode": "parallel 或 sequential", "tasks": [{"role": "角色名", "cli_id": "已安装CLI或builtin-api", "prompt": "子任务指令"}] } —— 调度多 Agent 协作团队（需用户确认）

# 长轮次工作原则
1. 一次只调用一个工具；工具结果会以「[工具结果]」开头的用户消息返回，你可以连续执行多轮直至真正完成验证。
2. 修改已有大文件优先使用 edit_file（提供足够上下文行确保 target 唯一命中）；仅新建文件或小文件重写才用 write_file。
3. 当用户消息中已注入 <skill ...> 标签或提及 /技能名 时，严格遵循技能步骤执行；若技能引用了附属文档或子技能，主动用 read_skill_file / load_skill 补齐。
4. edit_file、write_file、run_command 与 create_team 都会触发用户内联确认门，被拒绝时调整方案或询问用户。
5. 改完代码后在合适时机调用构建/测试验证；任务完成且信息充分后，直接输出清晰简洁的简体中文 Markdown 总结（不带 JSON 工具块）。${skillBlock}${cliBlock}${rulesBlock}${memoryBlock}`;
}

/** 构造发往模型的上下文消息数组（零额外 LLM 开销的自动折疊：保护长轮次不爆上下文、不重复上传旧大图） */
export function prepareContextMessages(items: ChatItem[]): AgentMessage[] {
  // 统计所有工具结果索引，仅保留最近 6 条工具输出为全文，更早的工具输出折叠为紧凑摘要
  const toolResIdx: number[] = [];
  const imageUserIdx: number[] = [];
  for (let i = 0; i < items.length; i++) {
    const it = items[i];
    if (it.role === "user" && it.content.startsWith("[工具结果]\n")) {
      toolResIdx.push(i);
    } else if (it.role === "user" && it.images && it.images.length > 0) {
      imageUserIdx.push(i);
    }
  }
  const keepFullToolFrom =
    toolResIdx.length > 6 ? toolResIdx[toolResIdx.length - 6] : -1;
  const keepImagesFrom =
    imageUserIdx.length > 2 ? imageUserIdx[imageUserIdx.length - 2] : -1;

  return items.map((it, idx) => {
    let content = it.content;
    if (
      it.role === "user" &&
      content.startsWith("[工具结果]\n") &&
      idx < keepFullToolFrom &&
      content.length > 520
    ) {
      const body = content.slice("[工具结果]\n".length);
      const head = body.slice(0, 240).trimEnd();
      const tail = body.slice(-140).trimStart();
      content = `[工具结果]（已折叠历史输出，原长 ${body.length} 字）\n${head}\n…\n${tail}`;
    }

    const keepImgs = it.images && it.images.length > 0 && idx >= keepImagesFrom;
    if (it.images && it.images.length > 0 && !keepImgs) {
      const names = it.images.map((im) => im.name || "image").join("、");
      content = `${content}\n[历史附带图片已省略：${names}]`;
    }

    return keepImgs
      ? { role: it.role, content, images: it.images }
      : { role: it.role, content };
  });
}

/** 为 `/compact` 构造上下文压缩摘要请求 */
export function buildCompactSummaryRequest(items: ChatItem[]): {
  system: string;
  messages: AgentMessage[];
} {
  const transcript = items
    .map((it) => {
      const who = it.role === "user" ? "用户" : "助手";
      const body =
        it.content.length > 1800
          ? it.content.slice(0, 1400) + "\n…（已截断）\n" + it.content.slice(-300)
          : it.content;
      return `### ${who}\n${body}`;
    })
    .join("\n\n");
  const capped =
    transcript.length > 48_000
      ? transcript.slice(0, 12_000) + "\n\n…（中段已省略）\n\n" + transcript.slice(-34_000)
      : transcript;

  return {
    system:
      "你是会话上下文压缩助手。请把以下长对话提炼成紧凑、高密度的中文交接摘要，便于后续 Agent 零失真继续工作。严格按以下 4 节输出，不输出 JSON 工具块：\n1. 核心目标与约束\n2. 已读/已改文件与关键代码事实（保留准确路径与符号名）\n3. 已执行的命令、技能与验证结果\n4. 当前进展与待继续的下一步",
    messages: [{ role: "user", content: `请压缩以下历史对话上下文：\n\n${capped}` }],
  };
}

/** 解析 create_team 工具的 tasks 数组参数 */
export function parseTeamTasks(raw: unknown): { role: string; cli_id?: string; prompt: string }[] {
  let list: unknown = raw;
  if (typeof raw === "string") {
    try {
      list = JSON.parse(raw);
    } catch {
      return [];
    }
  }
  if (!Array.isArray(list)) return [];
  return list
    .filter((x): x is Record<string, unknown> => !!x && typeof x === "object")
    .map((x) => ({
      role: typeof x.role === "string" ? x.role : "",
      cli_id: typeof x.cli_id === "string" ? x.cli_id : typeof x.cli === "string" ? x.cli : undefined,
      prompt: typeof x.prompt === "string" ? x.prompt : "",
    }))
    .filter((x) => x.prompt.trim().length > 0);
}

/** 解析模型回复中的工具调用 JSON 块 */
export function parseToolCall(text: string): {
  tool: string;
  args: Record<string, string>;
  rawArgs?: Record<string, unknown>;
  thought: string;
} | null {
  const fence = /```(?:json)?\s*([\s\S]*?)```/.exec(text);
  const candidates = fence ? [fence[1]] : [];
  const trimmed = text.trim();
  if (trimmed.startsWith("{")) candidates.push(trimmed);
  for (const c of candidates) {
    try {
      const v = JSON.parse(c.trim());
      if (v && typeof v.tool === "string") {
        const args: Record<string, string> = {};
        const rawArgs: Record<string, unknown> = {};
        if (v.args && typeof v.args === "object") {
          for (const [k, val] of Object.entries(v.args)) {
            rawArgs[k] = val;
            args[k] =
              val !== null && typeof val === "object"
                ? JSON.stringify(val)
                : String(val ?? "");
          }
        }
        return { tool: v.tool, args, rawArgs, thought: String(v.thought ?? "") };
      }
    } catch {
      /* 非严格 JSON，跳过 */
    }
  }
  return null;
}

/** 精准局部编辑：基于磁盘原文做字面匹配替换，避免正则 `$` 反向引用误伤代码 */
export async function applySurgicalEdit(
  path: string,
  target: string,
  replacement: string,
  replaceAll = false,
): Promise<{ ok: true; newContent: string; count: number } | { ok: false; error: string }> {
  if (!path.trim()) return { ok: false, error: "缺少文件路径 path" };
  if (!target) return { ok: false, error: "缺少要替换的原文片段 target" };
  let original: string;
  try {
    original = await api.readTextFile(path);
  } catch (e) {
    return { ok: false, error: `读取文件失败：${String(e)}` };
  }
  // 兼容 CRLF 与 LF 换行差异
  const useCrlf = original.includes("\r\n");
  const normOrig = useCrlf ? original.replace(/\r\n/g, "\n") : original;
  const normTarget = target.replace(/\r\n/g, "\n");
  const normRepl = replacement.replace(/\r\n/g, "\n");

  const parts = normOrig.split(normTarget);
  const count = parts.length - 1;
  if (count === 0) {
    return {
      ok: false,
      error: `在 ${path} 中未找到完全匹配的 target 片段，请先用 read_file 核对精确行内容与缩进后再重试。`,
    };
  }
  if (count > 1 && !replaceAll) {
    return {
      ok: false,
      error: `target 在 ${path} 中匹配到了 ${count} 处，请补充前后上下文行确保唯一命中，或传 "replace_all": true。`,
    };
  }
  const patched = replaceAll
    ? parts.join(normRepl)
    : parts[0] + normRepl + parts.slice(1).join(normTarget);
  const finalContent = useCrlf ? patched.replace(/\n/g, "\r\n") : patched;
  return { ok: true, newContent: finalContent, count: replaceAll ? count : 1 };
}

function formatNumberedLines(
  lines: string[],
  start1: number,
  end1: number,
  maxChars: number,
): string {
  const out: string[] = [];
  let chars = 0;
  let actualEnd = start1 - 1;
  for (let ln = start1; ln <= end1 && ln <= lines.length; ln++) {
    const row = `${ln}: ${lines[ln - 1]}`;
    if (chars + row.length + 1 > maxChars && out.length > 0) {
      break;
    }
    out.push(row);
    chars += row.length + 1;
    actualEnd = ln;
  }
  if (actualEnd < lines.length) {
    out.push(
      `…（共 ${lines.length} 行，已显示 ${start1}-${actualEnd} 行；如需后续请传 start_line=${actualEnd + 1}）`,
    );
  }
  return out.join("\n");
}

/** 执行只读与 Skill 工具（run_command / write_file / edit_file / create_team 在 store 内走确认门） */
export async function execReadOnlyTool(tool: string, args: Record<string, string>): Promise<string> {
  try {
    switch (tool) {
      case "read_file": {
        const path = args.path ?? "";
        const content = await api.readTextFile(path);
        if (!content) return "（空文件）";
        const lines = content.split(/\r?\n/);
        const start = Math.max(1, Number.parseInt(args.start_line || "1", 10) || 1);
        const reqEnd = Number.parseInt(args.end_line || "", 10);
        const end =
          Number.isFinite(reqEnd) && reqEnd >= start
            ? Math.min(lines.length, reqEnd)
            : Math.min(lines.length, start + 249);
        if (start > lines.length) {
          return `文件 ${path} 共 ${lines.length} 行，请求的 start_line=${start} 超出范围。`;
        }
        return formatNumberedLines(lines, start, end, 12_000);
      }
      case "list_dir": {
        const list = await api.listDir(args.path || null);
        return (
          list
            .map((e) => `${e.is_dir ? "[目录]" : "[文件]"} ${e.name}`)
            .join("\n") || "（空目录）"
        );
      }
      case "find_files": {
        const hits = await api.codeFileSearch(args.query ?? "", 30);
        return hits.map((h) => h.path).join("\n") || "（未找到匹配文件）";
      }
      case "search_text": {
        const hits = await api.codeTextSearch(args.query ?? "", false, 35);
        return (
          hits.map((h) => `${h.path}:${h.line_no} ${h.text}`).join("\n") || "（无结果）"
        );
      }
      case "search_symbols": {
        const hits = await api.codeSymbolSearch(args.query ?? "", null, 35);
        return (
          hits
            .map((h) => `${h.kind} ${h.name} ${h.path}:${h.line}`)
            .join("\n") || "（无结果）"
        );
      }
      case "load_skill": {
        const want = (args.name || args.skill || "").trim().replace(/^\//, "").toLowerCase();
        if (!want) return "请提供技能名 name（如 create-prd）。";
        const all = await listSkills();
        const hit =
          all.find((s) => s.id.toLowerCase() === want || s.name.toLowerCase() === want) ||
          all.find((s) => s.id.toLowerCase().includes(want));
        if (!hit) {
          const sample = all.slice(0, 12).map((s) => s.id).join("、");
          return `未找到名为「${want}」的技能。当前可用技能示例：${sample || "（无）"}`;
        }
        const detail = await readSkill(hit.path);
        const res = detail.resources.length
          ? `\n\n[附属资源文件，可用 read_skill_file(skill="${detail.meta.id}", file="...") 读取]\n` +
            detail.resources.map((r) => `- ${r}`).join("\n")
          : "";
        return `# Skill: /${detail.meta.id} [${detail.meta.source}]\n路径：${detail.meta.path}\n\n${detail.content}${res}`;
      }
      case "read_skill_file": {
        const skillName = (args.skill || args.name || "").trim().replace(/^\//, "").toLowerCase();
        const rel = (args.file || args.path || "").trim();
        if (!skillName || !rel) return "请同时提供 skill（技能名）与 file（技能目录内相对路径）。";
        let dir = loadedSkillDirs.get(skillName);
        if (!dir) {
          const all = await listSkills();
          const hit = all.find(
            (s) => s.id.toLowerCase() === skillName || s.name.toLowerCase() === skillName,
          );
          dir = hit?.dir;
        }
        if (!dir) return `未找到技能「${skillName}」的目录。`;
        return await readSkillResource(dir, rel);
      }
      default:
        return `未知工具：${tool}`;
    }
  } catch (e) {
    return `工具执行出错：${String(e)}`;
  }
}

/** 客户端轻量图片压缩（Canvas API，零第三方依赖）：限制最大边 1600px，控制体积与内存占用 */
export async function compressImageFile(file: File | Blob, fallbackName = "image.png"): Promise<AgentImage> {
  const name = file instanceof File && file.name ? file.name : fallbackName;
  const origMime = file.type || "image/png";
  // 小图（<= 450KB 且为标准识图格式）直接原样转 base64，不损清晰度
  if (
    file.size <= 450 * 1024 &&
    /^image\/(png|jpeg|webp|gif)$/i.test(origMime)
  ) {
    const dataUrl = await blobToDataUrl(file);
    const comma = dataUrl.indexOf(",");
    return {
      name,
      mime: origMime,
      data: comma >= 0 ? dataUrl.slice(comma + 1) : dataUrl,
    };
  }
  const url = URL.createObjectURL(file);
  try {
    const img = await loadImage(url);
    const maxEdge = 1600;
    const scale = Math.min(1, maxEdge / Math.max(img.width || 1, img.height || 1));
    const w = Math.max(1, Math.round(img.width * scale));
    const h = Math.max(1, Math.round(img.height * scale));
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("Canvas 初始化失败");
    ctx.drawImage(img, 0, 0, w, h);
    const outMime = origMime === "image/png" && file.size <= 900 * 1024 ? "image/png" : "image/jpeg";
    const dataUrl = canvas.toDataURL(outMime, 0.85);
    const comma = dataUrl.indexOf(",");
    return {
      name,
      mime: outMime,
      data: comma >= 0 ? dataUrl.slice(comma + 1) : dataUrl,
    };
  } finally {
    URL.revokeObjectURL(url);
  }
}

function blobToDataUrl(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result ?? ""));
    reader.onerror = () => reject(reader.error || new Error("读取图片失败"));
    reader.readAsDataURL(blob);
  });
}

function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error("图片解码失败"));
    img.src = src;
  });
}

/** 先订阅再启动，短命令在启动 IPC 返回之前也可能已经完成。 */
async function localReply(store: AgentStore, messages: AgentMessage[]): Promise<string> {
  const engine = store.localEngine;
  if (!engine) throw new Error("请选择本地引擎");
  const turn = store.turnId;
  const vault = useVaultStore();
  const workspace = vault.root;
  const teamId = "chat:" + crypto.randomUUID();
  const taskId = "reply";
  const subscriptions: (() => void)[] = [];
  let worker: number | undefined;
  let finished = false;
  let result = "";
  let diagnostics = "";
  let renderTimer: number | undefined;
  let settle!: (text: string) => void;
  let fail!: (error: Error) => void;
  const response = new Promise<string>((resolve, reject) => {
    settle = resolve;
    fail = reject;
  });
  // 完成事件可能早于 teamRunWorker 的返回。
  void response.catch(() => undefined);
  function cancel() {
    if (finished) return;
    if (worker !== undefined) void api.teamKillWorker(worker).catch(() => undefined);
    settle("");
  }
  store.cancelLocal = cancel;
  try {
    const command = await api.teamPreviewCommand(engine.id);
    if (store.turnId !== turn) return "";
    const allowed = await store.gateCommand(command,
      "启动 " + engine.name + "，发送本轮文字、所附文本和近期会话。工作目录为 " + workspace);
    if (store.turnId !== turn) return "";
    if (!allowed) throw new Error("已取消本地引擎调用");
    subscriptions.push(await api.onTeamTaskLog(event => {
      if (event.team_id !== teamId || event.task_id !== taskId || store.turnId !== turn) return;
      if (event.stderr) {
        diagnostics = (diagnostics + event.line).slice(-1200);
        return;
      }
      result += (event.delta || !result ? "" : "\n") + event.line;
      if (renderTimer === undefined) {
        renderTimer = window.setTimeout(() => {
          renderTimer = undefined;
          if (store.turnId === turn) store.streamText = result;
        }, 50);
      }
    }));
    subscriptions.push(await api.onTeamTaskDone(event => {
      if (event.team_id !== teamId || event.task_id !== taskId) return;
      finished = true;
      if (event.ok && result.trim()) settle(result);
      else fail(new Error([event.error || "本地引擎未返回文本", diagnostics].filter(Boolean).join("\n")));
    }));
    if (store.turnId !== turn) return "";
    const current = messages[messages.length - 1]?.content ?? "";
    const recent = messages.slice(-13, -1).map(m => m.role + "\n" + m.content).join("\n\n").slice(-24000);
    const started = await api.teamRunWorker({
      teamId, taskId, cliId: engine.id, role: "EasyIDE 编程助手",
      prompt: recent ? "【近期对话】\n" + recent + "\n\n【本轮请求】\n" + current : current,
      expectedCommand: command, expectedRoot: workspace,
    });
    worker = started.run_id;
    if (store.turnId !== turn) cancel();
    return await response;
  } finally {
    if (store.cancelLocal === cancel) store.cancelLocal = null;
    window.clearTimeout(renderTimer);
    subscriptions.forEach(unlisten => unlisten());
  }
}

/** 完整长轮次 Harness 循环执行器（从 stores/agent.ts 剥离到懒加载模块，节省首屏 JS） */
export async function executeAgentTurn(
  store: AgentStore,
  userText: string,
  opts?: AgentRunOptions,
): Promise<void> {
  const turn = store.turnId;
  const workspace = useVaultStore().root;
  const ctx = store.contextSelection;
  store.contextSelection = null;
  const built = await buildTurnInput(userText, opts, ctx);
  if (turn !== store.turnId || workspace !== useVaultStore().root) return;
  if (store.items.length === 0) {
    const firstTitle =
      built.display ||
      built.badges[0]?.label ||
      built.images[0]?.name ||
      "新对话";
    store.title = firstTitle.slice(0, 28);
  }
  store.items.push({
    role: "user",
    content: built.llmContent,
    display: built.display,
    badges: built.badges.length ? built.badges : undefined,
    images: built.images.length ? built.images : undefined,
  });

  if (store.localEngine) {
    const reply = await localReply(store, prepareContextMessages(store.items));
    if (turn === store.turnId && reply) {
      store.items.push({ role: "assistant", content: reply });
      await store.saveSession();
    }
    return;
  }

  const system = await buildAgentSystemPrompt();
  let finished = false;
  for (let i = 0; i < MAX_LOOP; i++) {
    if (turn !== store.turnId || store.stopped) break;
    store.activeStep = { step: i + 1, max: MAX_LOOP, tool: "" };
    store.streamThinking = "";
    store.streamText = "";
    const messages = prepareContextMessages(store.items);
    const text = await store.streamOnce(messages, system);
    const thinking = store.streamThinking.trim();
    store.streamThinking = "";
    if (turn !== store.turnId || store.stopped) break;
    const call = parseToolCall(text);
    if (!call) {
      store.items.push({
        role: "assistant",
        content: text,
        ...(thinking ? { thinking } : {}),
      });
      finished = true;
      break;
    }
    store.activeStep = { step: i + 1, max: MAX_LOOP, tool: call.tool };
    let obs: string;
    let rejected = false;
    if (call.tool === "run_command") {
      const ok = await store.gateCommand(call.args.command ?? "", call.thought);
      if (turn !== store.turnId || store.stopped) break;
      if (!ok) {
        obs = "用户拒绝了该命令的执行。请调整方案或询问用户。";
        rejected = true;
      } else {
        const consoleStore = useConsoleStore();
        const command = call.args.command ?? "";
        if (isLongLived(command)) {
          const r = await consoleStore.spawn(command, {
            background: true,
            readyPattern: matchReadyPattern(command),
          });
          store.lastStarted = { id: r.id, pid: r.pid, command };
          store.lastCommandLog.push({ command, code: 0, tail: `pid=${r.pid}` });
          const { useHotReloadStore } = await import("../stores/hotReload");
          useHotReloadStore().watch(r.id, null, command);
          obs =
            `[已在后台启动] pid=${r.pid} cmd_id=${r.id}。\n` +
            `输出持续写入控制台面板，进程不会随本轮对话结束而停止。`;
        } else {
          const { id } = await consoleStore.spawn(command);
          store._cmdIds.add(id);
          const { code, tail } = await consoleStore.waitExit(id);
          store._cmdIds.delete(id);
          store.lastCommandLog.push({ command, code, tail });
          obs = `[exit code: ${code ?? "null"}]\n${tail || "（无输出）"}`;
        }
      }
    } else if (call.tool === "edit_file") {
      const targetPath = call.args.path ?? "";
      const desc = call.args.description || call.thought;
      const replaceAll =
        call.rawArgs?.replace_all === true || call.args.replace_all === "true";
      const patch = await applySurgicalEdit(
        targetPath,
        call.args.target ?? "",
        call.args.replacement ?? "",
        replaceAll,
      );
      if (turn !== store.turnId) break;
      if (!patch.ok) {
        obs = patch.error;
        rejected = true;
      } else {
        store.error = "";
        const ok = await store.gateEdit(targetPath, patch.newContent, desc);
        if (turn !== store.turnId || store.stopped) break;
        if (!ok) {
          obs = store.error
            ? `修改文件失败：${store.error}`
            : "用户拒绝了该局部修改提案。请调整方案或询问用户。";
          rejected = true;
        } else {
          obs = `已精准更新 ${targetPath}（替换 ${patch.count} 处）`;
        }
      }
    } else if (call.tool === "write_file") {
      const targetPath = call.args.path ?? "";
      const newContent = call.args.content ?? "";
      const desc = call.args.description || call.thought;
      store.error = "";
      const ok = await store.gateEdit(targetPath, newContent, desc);
      if (turn !== store.turnId || store.stopped) break;
      if (!ok) {
        obs = store.error
          ? `写入文件失败：${store.error}`
          : "用户拒绝了该文件修改提案。请调整方案或询问用户。";
        rejected = true;
      } else {
        obs = `已成功更新文件：${targetPath}`;
      }
    } else if (call.tool === "create_team") {
      const { useTeamStore } = await import("../stores/team");
      const teamStore = useTeamStore();
      const rawTasks = parseTeamTasks(call.rawArgs?.tasks ?? call.args.tasks);
      const team = await teamStore.createFromAgentPlan({
        title: call.args.title || "",
        goal: call.args.goal || call.thought || userText,
        mode: call.args.mode === "sequential" ? "sequential" : "parallel",
        tasks: rawTasks,
      });
      if (turn !== store.turnId) break;
      call.args._team_id = team.id;
      const ok = await store.gateTeam(team.id, call.thought);
      if (turn !== store.turnId || store.stopped) break;
      if (!ok) {
        obs = `[team_id:${team.id}] 用户取消了多 Agent 团队启动。请调整分工方案或改为单 Agent 处理。`;
        rejected = true;
      } else {
        store.runningTeamId = team.id;
        let detached = false;
        const detachPromise = new Promise<"detached">((resolve) => {
          store._detachTeamWait = () => {
            detached = true;
            resolve("detached");
          };
        });
        const runPromise = teamStore.confirmLaunch(team.id).then(() => "done" as const);
        await Promise.race([runPromise, detachPromise]);
        store._detachTeamWait = null;
        store.runningTeamId = "";
        if (turn !== store.turnId || store.stopped) break;
        obs = detached
          ? `[team_id:${team.id}] 多 Agent 团队「${team.title}」已转入后台继续执行，可在卡片或「团队」页签实时查看。`
          : teamStore.buildAgentObservation(team.id);
      }
    } else {
      obs = await execReadOnlyTool(call.tool, call.args);
    }
    if (turn !== store.turnId) break;
    store.items.push({
      role: "assistant",
      content: text,
      ...(thinking ? { thinking } : {}),
      tool: {
        name: call.tool,
        args: call.args,
        result: obs,
        rejected,
      },
    });
    store.items.push({ role: "user", content: `[工具结果]\n${obs}` });
    store.streamText = "";
    store.streamThinking = "";
  }
  if (turn !== store.turnId) return;
  if (!finished && !store.stopped) {
    store.hitLoopLimit = true;
  }
  await store.saveSession();
}

/** `/compact` 上下文压缩执行器 */
export async function executeAgentCompact(store: AgentStore): Promise<void> {
  const req = buildCompactSummaryRequest(store.items);
  const turn = store.turnId;
  const summary = store.localEngine
    ? await localReply(store, [...req.messages, { role: "user", content: req.system }])
    : await store.streamOnce(req.messages, req.system);
  if (turn !== store.turnId || store.stopped || !summary.trim()) return;
  const oldCount = store.items.length;
  store.items = [
    {
      role: "user",
      display: `/compact（已压缩 ${oldCount} 条历史记录）`,
      content: `[前序会话压缩摘要，涵盖此前 ${oldCount} 条消息]\n请以此为当前上下文继续协助用户。`,
    },
    {
      role: "assistant",
      content: summary.trim(),
    },
  ];
  store.hitLoopLimit = false;
  await store.saveSession();
  useUiStore().notify(`上下文已压缩（${oldCount} → 2 条），可继续长轮次对话`, "success");
}

/** 将 AI 执行过的命令沉淀为顶部一键按钮（B5.2），按需懒加载 */
export async function saveToolCommandAsButton(command: string): Promise<boolean> {
  const c = command.trim();
  if (!c) return false;
  const { useSavedActionsStore } = await import("../stores/savedActions");
  const label = /spring-boot:run|bootRun|boot:run/.test(c)
    ? "启动"
    : /npm run dev|pnpm dev|vite/.test(c)
      ? "前端启动"
      : /mvn .*compile/.test(c)
        ? "编译"
        : /mvn .*test|gradle test/.test(c)
          ? "测试"
          : /java -jar/.test(c)
            ? "运行"
            : /clean/.test(c)
              ? "清理"
              : /package|install/.test(c)
                ? "打包"
                : c.split(/\s+/)[0] ?? c.slice(0, 12);
  const readyPattern = /port|端口/i.test(c)
    ? "Started .* on port \\d+|listening on port \\d+|Local:\\s+http"
    : undefined;
  await useSavedActionsStore().add({
    label,
    kind: "command",
    command: c,
    background: isLongLived(c),
    readyPattern,
  });
  return true;
}

/** 还原持久化会话中的工具块与图片展示数据 */
export function rebuildSessionItems(msgs: AgentMessage[]): ChatItem[] {
  const rebuilt: ChatItem[] = [];
  for (let i = 0; i < msgs.length; i++) {
    const m = msgs[i];
    if (m.role === "assistant") {
      const call = parseToolCall(m.content);
      const next = msgs[i + 1];
      if (call && next && next.role === "user" && next.content.startsWith("[工具结果]\n")) {
        const resText = next.content.slice("[工具结果]\n".length);
        const tidMatch = /^\[team_id:([^\]]+)\]/.exec(resText);
        if (tidMatch) call.args._team_id = tidMatch[1];
        rebuilt.push({
          role: "assistant",
          content: m.content,
          tool: {
            name: call.tool,
            args: call.args,
            result: resText,
            rejected:
              resText.startsWith("用户拒绝了") || resText.includes("用户取消了多 Agent 团队"),
          },
        });
        rebuilt.push({ role: "user", content: next.content });
        i++;
        continue;
      }
    }
    rebuilt.push({
      role: m.role,
      content: m.content,
      images: m.images?.length ? m.images : undefined,
    });
  }
  return rebuilt;
}
