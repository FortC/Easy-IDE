import { defineStore } from "pinia";
import { markRaw } from "vue";
import { api } from "../ipc/tauri";
import { useUiStore } from "./ui";

export interface ConsoleLine {
  line: string;
  stderr: boolean;
  /** 预计算的日志级别（入队时计算一次，避免每帧重跑数千次正则） */
  lvl?: "err" | "warn" | "normal";
}

export interface ConsoleProblem {
  msg: string;
  loc: string;
  file?: string;
  line?: number;
  severity?: "error" | "warn";
}

/**
 * 运行状态五态（B1/B2）
 * ready：长驻进程（Spring Boot / Tomcat / vite dev）输出命中 readyPattern 即就绪。
 */
export type RunStatus = "running" | "ready" | "done" | "failed" | "killed";

export interface ConsoleRun {
  id: number;
  command: string;
  startedAt: number;
  status: RunStatus;
  code: number | null;
  /** 非深度代理的普通行数组（配合 store.rev 帧合并刷新，避免数千行日志触发数千次 Vue Proxy 追踪） */
  lines: ConsoleLine[];
  /** 增量解析缓存的问题列表（每行仅解析一次，O(1) 均摊） */
  problems: ConsoleProblem[];
  pid: number;
  action?: string;
  label?: string;
  background: boolean;
  readyPattern?: string;
  readyAt?: number;
  stoppedByUser?: boolean;
}

export interface SpawnOutcome {
  id: number;
  pid: number;
}

const MAX_LINES_PER_RUN = 3000;
const MAX_PROBLEMS_PER_RUN = 200;

/** 缓存编译后的就绪正则，避免高频日志下反复 new RegExp */
const readyRegexCache = new Map<string, RegExp | null>();
function getReadyRegex(pattern?: string): RegExp | null {
  if (!pattern) return null;
  if (readyRegexCache.has(pattern)) return readyRegexCache.get(pattern) ?? null;
  try {
    const re = new RegExp(pattern, "i");
    readyRegexCache.set(pattern, re);
    return re;
  } catch {
    readyRegexCache.set(pattern, null);
    return null;
  }
}

/** 识别真正的错误行（区分 Tomcat java.util.logging 写到 stderr 的普通「信息:」日志） */
export function classifyLogLevel(line: string, stderr: boolean): "err" | "warn" | "normal" {
  const trimmed = line.trim();
  if (!trimmed) return "normal";
  // 明确的 INFO / 信息 行（Tomcat JUL 默认把 INFO 打到 stderr，不应整屏标红）
  if (/^(?:信息|INFO)\s*[:：]|\[INFO\]|\bINFO\b\s+\d+\s+---/.test(trimmed)) {
    return "normal";
  }
  if (
    /^(?:严重|SEVERE|FATAL|ERROR)\s*[:：]|\[(?:ERROR|FATAL)\]|\b(?:ERROR|FATAL|BUILD FAILURE)\b|Exception\b|Error:|Caused by:/i.test(
      trimmed,
    )
  ) {
    return "err";
  }
  if (/^(?:警告|WARNING|WARN)\s*[:：]|\[(?:WARNING|WARN)\]|\bWARN(?:ING)?\b/.test(trimmed)) {
    return "warn";
  }
  // 堆栈帧 `at pkg.Class.method(File.java:123)` 或 `... 28 more`
  if (/^(?:at\s+[\w.$]+\(|Caused by:|\.\.\.\s+\d+\s+more)/.test(trimmed)) {
    return "err";
  }
  // Tomcat JUL 时间戳头行（如 `十一月 23, 2026 3:56:35 下午 org.apache...`）：自身不算错误，保持中性
  if (/^\S+\s+\d{1,2},\s+\d{4}\s+\d{1,2}:\d{2}:\d{2}/.test(trimmed)) {
    return "normal";
  }
  return stderr ? "err" : "normal";
}

function parseProblemLine(raw: string): ConsoleProblem | null {
  const text = raw.trim();
  if (!text) return null;
  // Maven: [ERROR] /path/File.java:[12,5] msg
  const mvn = text.match(/\[(ERROR|WARNING)\]\s+(.+?):\[(\d+),(\d+)\]\s+(.*)$/);
  if (mvn) {
    return {
      loc: `${mvn[2].split(/[\\/]/).pop()}:${mvn[3]}`,
      msg: mvn[5].trim(),
      file: mvn[2].trim(),
      line: Number(mvn[3]),
      severity: mvn[1] === "WARNING" ? "warn" : "error",
    };
  }
  // TypeScript / vue-tsc: src/foo.ts(12,5): error TS2345: msg 或 src/foo.ts:12:5 - error TS2345: msg
  const tsc = text.match(/^(.+?\.(?:ts|tsx|vue|js|jsx))(?:\((\d+),\d+\)|:(\d+):\d+)\s*(?::|-)\s*(error|warning)\s*(.*)$/i);
  if (tsc) {
    const ln = Number(tsc[2] || tsc[3]);
    return {
      loc: `${tsc[1].split(/[\\/]/).pop()}:${ln}`,
      msg: tsc[5].trim(),
      file: tsc[1].trim(),
      line: ln,
      severity: tsc[4].toLowerCase() === "warning" ? "warn" : "error",
    };
  }
  // Rust / cargo: --> src/main.rs:42:10
  const rustLoc = text.match(/^-->\s+(.+?\.rs):(\d+):(\d+)/);
  if (rustLoc) {
    return {
      loc: `${rustLoc[1].split(/[\\/]/).pop()}:${rustLoc[2]}`,
      msg: `Rust 诊断位置 ${rustLoc[1]}:${rustLoc[2]}:${rustLoc[3]}`,
      file: rustLoc[1].trim(),
      line: Number(rustLoc[2]),
      severity: "error",
    };
  }
  // Python Traceback: File "app.py", line 18, in fn
  const pyLoc = text.match(/^File\s+"(.+?\.py)",\s+line\s+(\d+)(?:,\s+(.*))?$/);
  if (pyLoc) {
    return {
      loc: `${pyLoc[1].split(/[\\/]/).pop()}:${pyLoc[2]}`,
      msg: pyLoc[3] ? `Python 堆栈 ${pyLoc[3]}` : "Python 异常位置",
      file: pyLoc[1].trim(),
      line: Number(pyLoc[2]),
      severity: "error",
    };
  }
  // Gradle / javac: /path/File.java:12: error: msg
  const gradle = text.match(/^(.+?\.java):(\d+):?\s*(error|warning)?:?\s*(.*)$/i);
  if (gradle && /error|warning/i.test(text)) {
    return {
      loc: `${gradle[1].split(/[\\/]/).pop()}:${gradle[2]}`,
      msg: gradle[4].trim(),
      file: gradle[1].trim(),
      line: Number(gradle[2]),
      severity: gradle[3]?.toLowerCase() === "warning" ? "warn" : "error",
    };
  }
  // Java / Rust / Node 通用异常与构建失败头行
  if (
    /^(?:严重|SEVERE|FATAL)\s*[:：]|\[(?:ERROR|FATAL)\]|\bBUILD FAILURE\b|^error\[E\d+\]:|^(?:[\w.$]+(?:Exception|Error))(?::|\s|$)|^Caused by:/i.test(
      text,
    )
  ) {
    return {
      loc: "",
      msg: text.replace(/^\[?(?:ERROR|WARNING|FATAL|SEVERE|严重)\]?[:：\s]*/i, "").slice(0, 220),
      severity: "error",
    };
  }
  return null;
}

/** 帧合并待刷入队列（非响应式，避免 500 行/秒日志引发 500 次 Vue 更新） */
let pendingBatch: { id: number; line: string; stderr: boolean }[] = [];
let flushRaf: number | null = null;

/** 控制台：命令运行记录与输出流（帧合并入队 + 增量解析，低 CPU/内存占用） */
export const useConsoleStore = defineStore("console", {
  state: () => ({
    runs: [] as ConsoleRun[],
    /** 每次帧合并刷新递增，驱动控制台按帧轻量重算 */
    rev: 0,
    _bound: false,
    _resolvers: {} as Record<number, (r: { code: number | null }) => void>,
    _earlyEvents: {} as Record<
      number,
      { lines: ConsoleLine[]; exit?: { code: number | null }; ts: number }
    >,
  }),
  getters: {
    /** 仍在跑（含已就绪的长驻进程） */
    running: (s) => s.runs.filter((r) => r.status === "running" || r.status === "ready"),
    /** 仅「还在启动中」 */
    starting: (s) => s.runs.filter((r) => r.status === "running"),
    /** 已就绪的长驻进程 */
    ready: (s) => s.runs.filter((r) => r.status === "ready"),
    /** 全部已捕获的问题总数（供状态栏快捷徽标使用） */
    problemCount(): number {
      void this.rev;
      let total = 0;
      for (const r of this.runs) total += r.problems.length;
      return total;
    },
    /** 最近一次运行的末尾输出（修复报错场景用） */
    tail(): string {
      void this.rev;
      const run = this.runs[this.runs.length - 1];
      if (!run) return "";
      return run.lines
        .slice(-40)
        .map((l) => l.line)
        .join("\n");
    },
    activeOf(): (action: string) => ConsoleRun | undefined {
      return (action: string) => {
        for (let i = this.runs.length - 1; i >= 0; i--) {
          const r = this.runs[i];
          if (r.action === action && (r.status === "running" || r.status === "ready")) return r;
        }
        return undefined;
      };
    },
    lastOf(): (action: string) => ConsoleRun | undefined {
      return (action: string) => {
        for (let i = this.runs.length - 1; i >= 0; i--) {
          if (this.runs[i].action === action) return this.runs[i];
        }
        return undefined;
      };
    },
  },
  actions: {
    /** 帧合并刷入：把本帧所有到达的 stdout/stderr 行一次性写入，降低 ~10x CPU 开销 */
    _flushBatch() {
      flushRaf = null;
      if (!pendingBatch.length) return;
      const batch = pendingBatch;
      pendingBatch = [];

      const byId = new Map<number, ConsoleRun>();
      for (const r of this.runs) byId.set(r.id, r);
      const touched = new Set<ConsoleRun>();

      for (let i = 0; i < batch.length; i++) {
        const e = batch[i];
        const run = byId.get(e.id);
        const lvl = classifyLogLevel(e.line, e.stderr);
        if (!run) {
          const slot = (this._earlyEvents[e.id] ??= { lines: [], ts: Date.now() });
          slot.lines.push({ line: e.line, stderr: e.stderr, lvl });
          continue;
        }
        run.lines.push({ line: e.line, stderr: e.stderr, lvl });
        touched.add(run);
        // 增量就绪检测：同时检查 stdout 与 stderr（Tomcat JUL 启动成功日志走 stderr）
        if (run.status === "running" && run.readyPattern) {
          const re = getReadyRegex(run.readyPattern);
          if (re && re.test(e.line)) {
            run.status = "ready";
            run.readyAt = Date.now();
          }
        }
        // 增量问题抽取：每行仅正则匹配一次
        if (run.problems.length < MAX_PROBLEMS_PER_RUN) {
          const prob = parseProblemLine(e.line);
          if (prob) run.problems.push(prob);
        }
      }

      for (const run of touched) {
        if (run.lines.length > MAX_LINES_PER_RUN) {
          run.lines.splice(0, run.lines.length - MAX_LINES_PER_RUN);
        }
      }
      this.rev++;
    },
    _scheduleFlush() {
      if (flushRaf !== null) return;
      if (typeof requestAnimationFrame === "function" && !document.hidden) {
        flushRaf = requestAnimationFrame(() => this._flushBatch());
      } else {
        flushRaf = window.setTimeout(() => this._flushBatch(), 32);
      }
    },
    bindEvents() {
      if (this._bound) return;
      this._bound = true;
      void api.onConsoleOutput((e) => {
        pendingBatch.push(e);
        this._scheduleFlush();
      });
      void api.onConsoleOutputBatch((items) => {
        if (!items?.length) return;
        for (let i = 0; i < items.length; i++) pendingBatch.push(items[i]);
        this._scheduleFlush();
      });
      void api.onConsoleExit((e) => {
        // 退出前先同步排空当前缓冲，确保最后几行报错不丢
        this._flushBatch();
        const run = this.runs.find((r) => r.id === e.id);
        if (run) {
          if (e.code === 0 || e.code === null) run.status = "done";
          else if (run.stoppedByUser) run.status = "killed";
          else run.status = "failed";
          run.code = e.code;
          this.rev++;
        } else {
          const slot = (this._earlyEvents[e.id] ??= { lines: [], ts: Date.now() });
          slot.exit = { code: e.code };
        }
        this._resolvers[e.id]?.({ code: e.code });
        delete this._resolvers[e.id];
        void import("./hotReload").then((m) => m.useHotReloadStore().unwatch(e.id));
      });
    },
    async spawn(
      command: string,
      opts: { action?: string; background?: boolean; readyPattern?: string; label?: string } = {},
    ): Promise<SpawnOutcome> {
      const r = await api.agentRunCommand(command);
      this._track(r.id, command, {
        pid: r.pid,
        action: opts.action,
        label: opts.label,
        background: opts.background ?? false,
        readyPattern: opts.readyPattern,
      });
      useUiStore().consoleVisible = true;
      return r;
    },
    _track(
      id: number,
      command: string,
      opts: {
        action?: string;
        background?: boolean;
        readyPattern?: string;
        pid?: number;
        label?: string;
      } = {},
    ) {
      this._flushBatch();
      const existing = this.runs.find((r) => r.id === id);
      if (existing) {
        existing.action = opts.action ?? existing.action;
        existing.background = opts.background ?? existing.background;
        existing.readyPattern = opts.readyPattern ?? existing.readyPattern;
        existing.label = opts.label ?? existing.label;
        if (opts.pid) existing.pid = opts.pid;
        if (existing.status === "running" && existing.readyPattern) {
          const re = getReadyRegex(existing.readyPattern);
          if (re && existing.lines.slice(-400).some((l) => re.test(l.line))) {
            existing.status = "ready";
            existing.readyAt = Date.now();
          }
        }
        this.rev++;
        return existing;
      }
      const early = this._earlyEvents[id];
      delete this._earlyEvents[id];
      const now = Date.now();
      for (const k of Object.keys(this._earlyEvents)) {
        const nid = Number(k);
        if (now - this._earlyEvents[nid].ts > 15_000) delete this._earlyEvents[nid];
      }
      const initialLines = markRaw(early ? [...early.lines].slice(-MAX_LINES_PER_RUN) : []);
      const initialProblems = markRaw<ConsoleProblem[]>([]);
      for (const l of initialLines) {
        if (initialProblems.length >= MAX_PROBLEMS_PER_RUN) break;
        const p = parseProblemLine(l.line);
        if (p) initialProblems.push(p);
      }
      const run: ConsoleRun = {
        id,
        pid: opts.pid ?? 0,
        command,
        startedAt: now,
        status: "running",
        code: null,
        lines: initialLines,
        problems: initialProblems,
        action: opts.action,
        label: opts.label,
        background: opts.background ?? false,
        readyPattern: opts.readyPattern,
      };
      if (early?.exit) {
        run.code = early.exit.code;
        run.status = early.exit.code === 0 || early.exit.code === null ? "done" : "failed";
      } else if (run.readyPattern) {
        const re = getReadyRegex(run.readyPattern);
        if (re && run.lines.some((l) => re.test(l.line))) {
          run.status = "ready";
          run.readyAt = now;
        }
      }
      this.runs.push(run);
      if (this.runs.length > 30) this.runs.splice(0, this.runs.length - 30);
      this.rev++;
      return run;
    },
    trackSpawned(
      id: number,
      command: string,
      opts: {
        action?: string;
        background?: boolean;
        readyPattern?: string;
        pid?: number;
        label?: string;
      } = {},
    ) {
      const r = this._track(id, command, opts);
      useUiStore().consoleVisible = true;
      return r;
    },
    async run(command: string): Promise<{ code: number | null; tail: string }> {
      const r = await this.spawn(command);
      return this.waitExit(r.id);
    },
    async attach(id: number, command: string): Promise<{ code: number | null; tail: string }> {
      if (!this.runs.find((r) => r.id === id)) this._track(id, command);
      return this.waitExit(id);
    },
    async waitExit(id: number, timeoutMs = 600_000): Promise<{ code: number | null; tail: string }> {
      const run = this.runs.find((r) => r.id === id);
      if (run && run.status !== "running" && run.status !== "ready") {
        return { code: run.code, tail: this._tailOf(id) };
      }
      const code = await new Promise<number | null>((resolve) => {
        let settled = false;
        const finish = (c: number | null) => {
          if (settled) return;
          settled = true;
          clearInterval(timer);
          clearTimeout(deadline);
          delete this._resolvers[id];
          resolve(c);
        };
        this._resolvers[id] = (r) => finish(r.code);
        const timer = setInterval(async () => {
          const r = this.runs.find((x) => x.id === id);
          if (!r || (r.status !== "running" && r.status !== "ready")) {
            finish(r?.code ?? null);
            return;
          }
          try {
            const live = await api.agentListRunning();
            const hit = live.find((p) => p.id === id);
            if (!hit || !hit.alive) {
              if (r.status === "running" || r.status === "ready") {
                r.status = r.stoppedByUser ? "killed" : "done";
              }
              finish(r.code);
            }
          } catch {
            /* 忽略瞬时异常 */
          }
        }, 2000);
        const deadline = setTimeout(() => {
          finish(this.runs.find((r) => r.id === id)?.code ?? null);
        }, timeoutMs);
      });
      return { code, tail: this._tailOf(id) };
    },
    _tailOf(id: number): string {
      this._flushBatch();
      const run = this.runs.find((x) => x.id === id);
      return (run?.lines ?? [])
        .slice(-60)
        .map((l) => l.line)
        .join("\n");
    },
    stop(id: number) {
      const run = this.runs.find((r) => r.id === id);
      if (run) run.stoppedByUser = true;
      void api.agentKillCommand(id);
    },
    kill(id: number) {
      this.stop(id);
    },
    killAll() {
      for (const r of this.runs) {
        if (r.status === "running" || r.status === "ready") this.stop(r.id);
      }
    },
    /** 清空日志（对标 IDEA：移除已结束记录，同时清空仍在运行进程的日志缓冲，便于观察下一次请求） */
    clear() {
      this._flushBatch();
      const alive = this.runs.filter((r) => r.status === "running" || r.status === "ready");
      for (const r of alive) {
        r.lines.length = 0;
        r.problems.length = 0;
      }
      this.runs = alive;
      this.rev++;
    },
  },
});
