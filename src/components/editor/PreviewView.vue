<template>
  <div ref="previewEl" class="md-preview markdown-rendered" @click="onClick" @scroll="onPreviewScroll" />
</template>

<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from "vue";
import { api } from "../../ipc/tauri";
import { useEditorStore } from "../../stores/editor";
import { useNotesIndexStore } from "../../stores/notesIndex";
import { useSettingsStore } from "../../stores/settings";
import { useUiStore } from "../../stores/ui";
import {
  emdAssetUrl,
  extractBlock,
  extractSection,
  slugify,
  stripFrontmatter,
} from "../../lib/markdown/renderer";
import { isImageName, resolveAssetPath, resolveTarget } from "../../lib/markdown/links";
import { t, tf } from "../../i18n";

const editor = useEditorStore();
const indexStore = useNotesIndexStore();
const settings = useSettingsStore();
const ui = useUiStore();
const previewEl = ref<HTMLElement>();
const emit = defineEmits<{ jump: [target: { path?: string; anchor?: string; line?: number }] }>();

// 性能：markdown-it 懒加载（PreviewView 仅在「预览/分屏」模式才挂载，
// 不该让首屏主包带上 markdown-it）
type MdModule = typeof import("../../lib/markdown/md-render");
let mdMod: MdModule | null = null;
async function md(): Promise<MdModule> {
  if (!mdMod) mdMod = await import("../../lib/markdown/md-render");
  return mdMod;
}

async function renderMd(content: string, sourcePath?: string): Promise<string> {
  const m = await md();
  return m.renderMarkdown(content, {
    resolveNote: (t) => resolveTarget(t, indexStore.notes).path,
    attachmentsDir: settings.data.attachments_dir,
    sourcePath,
  });
}

let renderSeq = 0;
let renderTimer: ReturnType<typeof setTimeout> | null = null;
let lastRenderedPath = "";

async function doRender(path: string, content: string) {
  if (!previewEl.value) return;
  const seq = ++renderSeq;
  if (!path) {
    previewEl.value.innerHTML = "";
    return;
  }
  const rendered = await renderMd(content, path);
  if (seq !== renderSeq || !previewEl.value) return;
  previewEl.value.innerHTML = rendered;
  await fillEmbeds(previewEl.value, 0, seq);
  if (seq !== renderSeq) return;
  handlePendingJump();
}

watch(
  () => [editor.activePath, editor.content] as const,
  ([path, content]) => {
    if (renderTimer) {
      clearTimeout(renderTimer);
      renderTimer = null;
    }
    // 切换文件立即渲染（0ms）；同文件打字 120ms 去抖，避免每次按键重绘全篇 DOM
    if (path !== lastRenderedPath) {
      lastRenderedPath = path;
      void doRender(path, content);
      return;
    }
    renderTimer = setTimeout(() => {
      renderTimer = null;
      void doRender(path, content);
    }, 120);
  },
  { immediate: true },
);

// ---- 分屏双向同步滚动（防互锁，只读 scrollRatio，零重排抖动） ----
let syncLockUntil = 0;
let scrollRaf = 0;

function onPreviewScroll() {
  if (editor.mode !== "split" || !previewEl.value) return;
  if (performance.now() < syncLockUntil) return;
  if (scrollRaf) return;
  scrollRaf = requestAnimationFrame(() => {
    scrollRaf = 0;
    const el = previewEl.value;
    if (!el) return;
    const max = el.scrollHeight - el.clientHeight;
    if (max <= 0) return;
    window.dispatchEvent(new CustomEvent("emd-preview-scroll", { detail: el.scrollTop / max }));
  });
}

function onEditorScroll(ev: Event) {
  if (editor.mode !== "split" || !previewEl.value) return;
  const ratio = (ev as CustomEvent<number>).detail;
  if (typeof ratio !== "number" || Number.isNaN(ratio)) return;
  const el = previewEl.value;
  const max = el.scrollHeight - el.clientHeight;
  if (max <= 0) return;
  syncLockUntil = performance.now() + 120;
  el.scrollTop = ratio * max;
}

function onScrollHeading(ev: Event) {
  const heading = (ev as CustomEvent<string>).detail;
  if (typeof heading === "string" && heading) scrollAnchor(heading);
}

onMounted(() => {
  window.addEventListener("emd-editor-scroll", onEditorScroll);
  window.addEventListener("emd-scroll-heading", onScrollHeading);
  if (previewEl.value && editor.activePath) {
    lastRenderedPath = editor.activePath;
    void doRender(editor.activePath, editor.content);
  }
});

// ---- 嵌入内容异步填充（![[ ]]） ----
function escAttr(s: string): string {
  return s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}

async function fillEmbeds(root: HTMLElement, depth: number, seq: number) {
  if (depth > 3 || seq !== renderSeq) return;
  const nodes = Array.from(root.querySelectorAll<HTMLElement>(".emd-embed"));
  for (const node of nodes) {
    if (seq !== renderSeq) return;
    const target = node.dataset.embedTarget || "";
    const sub = node.dataset.embedSub || "";
    if (!target && !sub) continue;
    try {
      if (isImageName(target)) {
        const rel = resolveAssetPath(target, settings.data.attachments_dir, editor.activePath);
        node.innerHTML = `<img src="${escAttr(emdAssetUrl(rel))}" alt="${escAttr(target)}" />`;
        continue;
      }
      const resolved = resolveTarget(target, indexStore.notes).path;
      if (!resolved) {
        node.innerHTML = `<div class="emd-embed-missing">${escAttr(tf("pv.notFound", { name: target || sub }))}</div>`;
        continue;
      }
      const raw = await api.readTextFile(resolved);
      if (seq !== renderSeq) return;
      const noteIndex = indexStore.byPath[resolved];
      let body = raw;
      if (sub.startsWith("^")) {
        body = extractBlock(raw, sub.slice(1));
      } else if (sub) {
        body = extractSection(raw, sub);
      }
      const inner = await renderMd(body, resolved);
      if (seq !== renderSeq) return;
      const title = noteIndex?.title || target;
      node.innerHTML = `<div class="emd-embed-head"><a class="internal-link" data-target="${escAttr(target)}" data-subpath="" href="javascript:void(0)">${escAttr(title)}</a></div><div class="emd-embed-body">${inner}</div>`;
      await fillEmbeds(node, depth + 1, seq);
    } catch {
      node.innerHTML = `<div class="emd-embed-missing">${escAttr(t("pv.readFail"))}</div>`;
    }
  }
}

/** 预览区直接勾选/取消勾选第 targetIdx 个任务项并写回源文（跳过围栏代码块） */
function toggleTaskInSource(targetIdx: number, checked: boolean) {
  const full = editor.content;
  const { bodyStartLine } = stripFrontmatter(full);
  const lines = full.split("\n");
  let idx = 0;
  let inFence = false;
  let fenceChar = "";
  let fenceLen = 0;
  const taskRe = /^(\s*(?:[-*+]|\d+\.)\s+\[)([ xX])(\]\s)/;
  for (let i = bodyStartLine; i < lines.length; i++) {
    const trimmed = lines[i].replace(/^[ \t>]+/, "");
    const f = /^(`{3,}|~{3,})(.*)$/.exec(trimmed);
    if (f) {
      if (!inFence) {
        inFence = true;
        fenceChar = f[1][0];
        fenceLen = f[1].length;
        continue;
      }
      if (f[1][0] === fenceChar && f[1].length >= fenceLen && f[2].trim() === "") {
        inFence = false;
        continue;
      }
    }
    if (inFence) continue;
    const m = taskRe.exec(lines[i]);
    if (!m) continue;
    if (idx === targetIdx) {
      lines[i] = lines[i].replace(taskRe, `$1${checked ? "x" : " "}$3`);
      editor.setContent(lines.join("\n"));
      return;
    }
    idx++;
  }
}

// ---- 点击：任务勾选 / 代码块复制 / 内链跳转 / 未解析创建 / 标签 / 外链 ----
function onClick(ev: MouseEvent) {
  const targetEl = ev.target as HTMLElement;
  // 1) 任务列表复选框交互写回源文
  if (targetEl instanceof HTMLInputElement && targetEl.classList.contains("md-task")) {
    const rawIdx = targetEl.dataset.taskIdx;
    if (rawIdx !== undefined) {
      toggleTaskInSource(Number(rawIdx), targetEl.checked);
    }
    return;
  }
  // 2) 代码块一键复制
  const codeBtn = targetEl.closest<HTMLButtonElement>("[data-code-action]");
  if (codeBtn) {
    const block = codeBtn.closest(".md-code-block");
    const code = block?.querySelector("pre code")?.textContent ?? "";
    if (codeBtn.dataset.codeAction === "copy" && code) {
      void navigator.clipboard.writeText(code).then(() => {
        const old = codeBtn.textContent;
        codeBtn.textContent = "已复制";
        setTimeout(() => {
          codeBtn.textContent = old || "复制";
        }, 1200);
      });
    }
    return;
  }
  const a = targetEl.closest("a");
  if (!a) return;
  if (a.classList.contains("internal-link")) {
    const target = a.dataset.target || "";
    const sub = a.dataset.subpath || "";
    goInternal(target, sub);
  } else if (a.classList.contains("md-tag")) {
    ui.leftVisible = true;
    ui.leftTab = "tags";
    window.dispatchEvent(new CustomEvent("emd-select-tag", { detail: a.dataset.tag }));
  } else if (a.href && /^https?:/i.test(a.href)) {
    ev.preventDefault();
    window.open(a.href, "_blank");
  }
}

async function goInternal(target: string, sub: string) {
  if (!target && sub) {
    // 同页引用
    if (sub.startsWith("^")) {
      scrollBlock(sub.slice(1));
    } else {
      scrollAnchor(sub);
    }
    return;
  }
  const res = resolveTarget(target, indexStore.notes);
  if (!res.path) {
    // 未解析 → 询问创建
    if (await ui.confirm(`${t("pv.createConfirm").replace("{name}", target)}`, { title: "新建笔记" })) {
      const { useVaultStore } = await import("../../stores/vault");
      const vault = useVaultStore();
      await vault.newNote(null, target);
    }
    return;
  }
  if (sub.startsWith("^")) {
    const noteIdx = indexStore.byPath[res.path];
    const blk = noteIdx?.block_ids.find((b) => b.id === sub.slice(1));
    emit("jump", { path: res.path, line: blk?.line });
  } else if (sub) {
    emit("jump", { path: res.path, anchor: sub });
  } else {
    emit("jump", { path: res.path });
  }
}

function scrollAnchor(headingText: string) {
  const slug = slugify(headingText);
  const el =
    previewEl.value?.querySelector(`#emd-h-${CSS.escape(slug)}`) ||
    Array.from(previewEl.value?.querySelectorAll("[data-heading]") || []).find(
      (e) => (e as HTMLElement).dataset.heading === headingText,
    );
  el?.scrollIntoView({ behavior: "smooth", block: "start" });
}

function scrollBlock(id: string) {
  const noteIdx = indexStore.byPath[editor.activePath];
  const blk = noteIdx?.block_ids.find((b) => b.id === id);
  if (blk && ui.view === "editor") {
    // 分屏/预览模式下直接滚动行不可行，跳源码行
    window.dispatchEvent(new CustomEvent("emd-goto-line", { detail: blk.line }));
  }
}

function handlePendingJump() {
  const jump = editor.pendingJump;
  if (!jump) return;
  editor.pendingJump = null;
  if (jump.anchor) setTimeout(() => scrollAnchor(jump.anchor!), 50);
  if (jump.line !== undefined)
    setTimeout(
      () => window.dispatchEvent(new CustomEvent("emd-goto-line", { detail: jump.line })),
      50,
    );
}

onUnmounted(() => {
  renderSeq++;
  if (renderTimer) clearTimeout(renderTimer);
  if (scrollRaf) cancelAnimationFrame(scrollRaf);
  window.removeEventListener("emd-editor-scroll", onEditorScroll);
  window.removeEventListener("emd-scroll-heading", onScrollHeading);
});
</script>

<style>
.md-preview {
  height: 100%;
  overflow-y: auto;
  padding: 24px 32px 60vh;
  background: var(--background-primary);
  color: var(--text-normal);
  font-family: var(--font-text);
  font-size: var(--font-text-size);
  line-height: 1.65;
  user-select: text;
}

/* ---------- Obsidian 风格 markdown 渲染 ---------- */
.markdown-rendered h1,
.markdown-rendered h2,
.markdown-rendered h3,
.markdown-rendered h4,
.markdown-rendered h5,
.markdown-rendered h6 {
  font-weight: 650;
  line-height: 1.35;
  margin: 1.4em 0 0.5em;
  scroll-margin-top: 16px;
}
.markdown-rendered h1 { font-size: 1.75em; }
.markdown-rendered h2 { font-size: 1.5em; }
.markdown-rendered h3 { font-size: 1.25em; }
.markdown-rendered h4 { font-size: 1.1em; }
.markdown-rendered p { margin: 0.4em 0 0.9em; }
.markdown-rendered ul,
.markdown-rendered ol { margin: 0.4em 0 0.9em; padding-left: 1.6em; }
.markdown-rendered li { margin: 0.15em 0; }
.markdown-rendered blockquote {
  border-left: 3px solid var(--blockquote-border-color);
  margin: 0.9em 0;
  padding: 0.1em 1em;
  color: var(--text-muted);
}
.markdown-rendered code {
  font-family: var(--font-mono);
  font-size: 0.86em;
  background: var(--code-background);
  color: var(--code-normal);
  border-radius: var(--radius-s);
  padding: 0.1em 0.35em;
}
.markdown-rendered pre {
  background: var(--background-secondary);
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  padding: 12px 14px;
  overflow-x: auto;
  margin: 0.9em 0;
}
.markdown-rendered pre code {
  background: none;
  padding: 0;
}
.markdown-rendered a.internal-link {
  color: var(--link-color);
  text-decoration: none;
}
.markdown-rendered a.internal-link:hover {
  color: var(--link-color-hover);
  text-decoration: underline;
}
.markdown-rendered a.internal-link.is-unresolved {
  color: var(--link-unresolved-color);
  opacity: var(--link-unresolved-opacity);
  text-decoration-style: dashed;
}
.markdown-rendered a:not(.internal-link):not(.md-tag) {
  color: var(--link-color);
}
.markdown-rendered a.md-tag {
  display: inline-block;
  background: var(--tag-background);
  color: var(--tag-color);
  border-radius: var(--radius-m);
  padding: 1px 8px;
  font-size: 0.85em;
  text-decoration: none;
  line-height: 1.5;
}
.markdown-rendered a.md-tag:hover {
  background: var(--tag-background-hover);
}
.markdown-rendered mark.md-mark {
  background: rgba(255, 208, 0, 0.28);
  color: inherit;
  border-radius: var(--radius-s);
  padding: 0 3px;
}
.markdown-rendered img {
  max-width: 100%;
  border-radius: var(--radius-s);
}
.markdown-rendered hr {
  border: none;
  border-top: 1px solid var(--hr-color);
  margin: 1.8em 0;
}
.markdown-rendered table {
  border-collapse: collapse;
  margin: 0.9em 0;
}
.markdown-rendered th,
.markdown-rendered td {
  border: 1px solid var(--background-modifier-border);
  padding: 6px 12px;
}
.markdown-rendered th { background: var(--background-secondary); }
.markdown-rendered input.md-task {
  margin-right: 6px;
  accent-color: var(--interactive-accent);
  cursor: pointer;
}
.markdown-rendered li.md-task-li {
  list-style: none;
  margin-left: -1.35em;
}

/* ---------- 代码块顶部语言栏与一键复制 ---------- */
.markdown-rendered .md-code-block {
  margin: 0.9em 0;
  border: 1px solid var(--background-modifier-border);
  border-radius: var(--radius-m);
  background: var(--background-secondary);
  overflow: hidden;
}
.markdown-rendered .md-code-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 4px 10px;
  border-bottom: 1px solid var(--background-modifier-border);
  font-family: var(--font-ui);
  font-size: var(--font-ui-smaller);
  color: var(--text-faint);
}
.markdown-rendered .md-code-ops {
  display: flex;
  gap: 6px;
}
.markdown-rendered .md-code-act {
  padding: 1px 7px;
  border-radius: var(--radius-s);
  color: var(--text-muted);
  font-size: var(--font-ui-smaller);
  transition: background var(--anim-hover), color var(--anim-hover);
}
.markdown-rendered .md-code-act:hover {
  background: var(--background-modifier-hover);
  color: var(--text-normal);
}
.markdown-rendered .md-code-ins {
  display: none;
}
.markdown-rendered .md-code-block pre {
  margin: 0;
  border: none;
  border-radius: 0;
}

/* ---------- Obsidian 风格 Callout 提示块 ---------- */
.markdown-rendered .md-callout {
  margin: 0.9em 0;
  padding: 10px 14px;
  border-radius: var(--radius-m);
  border: 1px solid var(--background-modifier-border);
  border-left: 3px solid var(--interactive-accent);
  background: var(--background-secondary);
}
.markdown-rendered .md-callout.is-tip {
  border-left-color: var(--text-success);
}
.markdown-rendered .md-callout.is-warn {
  border-left-color: var(--text-warning);
}
.markdown-rendered .md-callout.is-important {
  border-left-color: var(--text-accent);
}
.markdown-rendered .md-callout-title {
  font-weight: 600;
  font-size: 0.92em;
  color: var(--text-normal);
  margin-bottom: 4px;
}
.markdown-rendered .md-callout-body > :last-child {
  margin-bottom: 0;
}

/* ---------- 嵌入块 ---------- */
.markdown-rendered .emd-embed {
  margin: 0.6em 0;
}
.markdown-rendered .emd-embed .emd-embed-head {
  border-left: 3px solid var(--text-accent);
  padding-left: 8px;
  font-size: 0.85em;
  margin-bottom: 2px;
}
.markdown-rendered .emd-embed .emd-embed-body {
  border-left: 3px solid var(--background-modifier-border);
  padding: 0.2em 0 0.2em 12px;
  font-size: 0.95em;
}
.markdown-rendered .emd-embed-missing {
  border: 1px dashed var(--background-modifier-border-hover);
  border-radius: var(--radius-m);
  color: var(--text-faint);
  padding: 6px 10px;
  font-size: 0.85em;
}
</style>
