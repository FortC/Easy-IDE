import type { Terminal } from "@xterm/xterm";
import type { FitAddon } from "@xterm/addon-fit";
import { api } from "../ipc/tauri";

let xtermStyleInjected = false;
function injectStyle(css: string) {
  if (xtermStyleInjected) return;
  xtermStyleInjected = true;
  const el = document.createElement("style");
  el.dataset.emd = "xterm";
  el.textContent = css;
  document.head.appendChild(el);
}

export function buildTermTheme(theme: string) {
  const cs = getComputedStyle(document.documentElement);
  const v = (name: string, fallback: string) => cs.getPropertyValue(name).trim() || fallback;
  const isLight = theme === "light";
  return {
    background: v("--background-primary", isLight ? "#ffffff" : "#1e1e1e"),
    foreground: v("--text-normal", isLight ? "#222222" : "#dcddde"),
    cursor: v("--interactive-accent", "#8b6cef"),
    cursorAccent: v("--background-primary", isLight ? "#ffffff" : "#1e1e1e"),
    selectionBackground: isLight ? "rgba(139, 108, 239, 0.22)" : "rgba(139, 108, 239, 0.32)",
    black: isLight ? "#24292f" : "#1e1e1e",
    red: isLight ? "#cf222e" : "#e93147",
    green: isLight ? "#1a7f37" : "#4aa662",
    yellow: isLight ? "#9a6700" : "#d29922",
    blue: isLight ? "#0969da" : "#569cd6",
    magenta: isLight ? "#8250df" : "#a882ff",
    cyan: isLight ? "#1b7c83" : "#4ec9b0",
    white: isLight ? "#6e7781" : "#dcddde",
  };
}

function decodeB64Bytes(b64: string): Uint8Array {
  return Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
}

export interface TermSession {
  setTheme(theme: string): void;
  write(data: string): void;
  focus(): void;
  kill(): void;
  dispose(): void;
}

/** 按需创建交互终端（仅首次切换到「终端」页签时加载 xterm 与本模块，零首屏占用） */
export async function mountTerminal(
  host: HTMLElement,
  theme: string,
  onDead: () => void,
): Promise<TermSession> {
  let term: Terminal | null = null;
  let fit: FitAddon | null = null;
  let termId = 0;
  let earlyBytes: Uint8Array[] = [];
  let ro: ResizeObserver | null = null;
  let fitRaf = 0;
  let disposed = false;

  const [{ Terminal: T }, { FitAddon: F }] = await Promise.all([
    import("@xterm/xterm"),
    import("@xterm/addon-fit"),
    import("@xterm/xterm/css/xterm.css?inline").then((m) => injectStyle(m.default)),
  ]);

  const unOut = await api.onTerminalOut((e) => {
    const bytes = decodeB64Bytes(e.data);
    if (e.id === termId && term) term.write(bytes);
    else if (!termId && !disposed) earlyBytes.push(bytes);
  });
  const unExit = await api.onTerminalExit((e) => {
    if (e.id === termId && term) {
      term.write(`\r\n\x1b[90m[会话已结束 exit ${e.code ?? "null"}]\x1b[0m\r\n`);
      termId = 0;
      onDead();
    }
  });

  if (disposed) {
    unOut();
    unExit();
    return { setTheme: () => {}, write: () => {}, focus: () => {}, kill: () => {}, dispose: () => {} };
  }

  const t0 = new T({
    fontFamily: "JetBrains Mono, Cascadia Code, Consolas, monospace",
    fontSize: 13,
    cursorBlink: true,
    theme: buildTermTheme(theme),
  });
  const f0 = new F();
  t0.loadAddon(f0);
  t0.open(host);
  t0.element?.focus();
  t0.onData((d) => {
    if (termId) void api.terminalWrite(termId, d);
  });
  term = t0;
  fit = f0;
  f0.fit();

  try {
    termId = await api.terminalCreate(t0.cols, t0.rows);
    for (const chunk of earlyBytes) t0.write(chunk);
    earlyBytes = [];
  } catch (e) {
    t0.writeln(`\x1b[31m终端创建失败：${String(e)}\x1b[0m`);
  }

  ro = new ResizeObserver(() => {
    if (fitRaf) return;
    fitRaf = requestAnimationFrame(() => {
      fitRaf = 0;
      if (disposed || !fit || !term || !termId) return;
      try {
        fit.fit();
        void api.terminalResize(termId, term.cols, term.rows);
      } catch {
        /* 忽略 */
      }
    });
  });
  ro.observe(host);

  return {
    setTheme(next: string) {
      if (term) term.options.theme = buildTermTheme(next);
    },
    write(data: string) {
      if (termId) void api.terminalWrite(termId, data);
    },
    focus() {
      term?.focus();
    },
    kill() {
      if (termId) void api.terminalKill(termId);
    },
    dispose() {
      disposed = true;
      if (fitRaf) {
        cancelAnimationFrame(fitRaf);
        fitRaf = 0;
      }
      unOut();
      unExit();
      ro?.disconnect();
      ro = null;
      if (termId) {
        void api.terminalKill(termId).catch(() => undefined);
        termId = 0;
      }
      term?.dispose();
      term = null;
      fit = null;
      earlyBytes = [];
    },
  };
}
