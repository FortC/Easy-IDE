import { api } from "../ipc/tauri";
import { useVaultStore } from "../stores/vault";
import { useNotesIndexStore } from "../stores/notesIndex";
import { useUiStore } from "../stores/ui";
import { t } from "../i18n";

/** 打开系统文件选择器导入文件到指定目录（懒加载，减小首屏体积） */
export async function importFilesDialog(folder?: string | null): Promise<void> {
  const vault = useVaultStore();
  const indexStore = useNotesIndexStore();
  const { open } = await import("@tauri-apps/plugin-dialog");
  const files = await open({
    multiple: true,
    filters: [
      {
        name: t("fe.importFilter"),
        extensions: ["md", "markdown", "canvas", "png", "jpg", "jpeg", "gif", "webp", "svg", "pdf"],
      },
    ],
  });
  if (!files || (Array.isArray(files) && files.length === 0)) return;
  const paths = Array.isArray(files) ? files : [files];
  try {
    const imported = await api.importFiles(paths, folder ?? null);
    for (const rel of imported) await vault.refreshParents(rel);
    await vault.refreshDir("");
    await indexStore.rebuild();
    vault.refreshVcsSoon();
    useUiStore().notify(`已导入 ${imported.length} 个文件`, "success");
  } catch (e) {
    useUiStore().notify(`${t("fe.importFail")}: ${e}`, "error");
  }
}

/** 推断当前目录树聚焦路径对应的目标文件夹（选中目录 → 该目录；选中文件 → 所在父目录；未选 → 项目根） */
function resolveTargetDir(): string {
  const vault = useVaultStore();
  const focused = vault.focusedTreePath;
  if (!focused) return "";
  const slash = focused.lastIndexOf("/");
  const parent = slash === -1 ? "" : focused.slice(0, slash);
  const siblings = vault.dirCache[parent];
  const hit = siblings?.find((e) => e.path === focused);
  if (hit) return hit.is_dir ? hit.path : parent;
  // 若目录尚未在父缓存命中，但自身已作为目录键缓存过，仍视为目录
  if (vault.dirCache[focused]) return focused;
  return parent;
}

/** 从系统剪贴板粘贴外部复制的文件/文件夹到左侧目录树（懒加载模块，零首屏负担） */
export async function pasteExternalFilesToTree(explicitDir?: string | null): Promise<void> {
  const vault = useVaultStore();
  const ui = useUiStore();
  const indexStore = useNotesIndexStore();
  const targetDir = explicitDir !== undefined ? (explicitDir ?? "") : resolveTargetDir();
  try {
    const pasted = await api.pasteClipboardFiles(targetDir || null);
    if (!pasted.length) {
      ui.notify("剪贴板中没有可粘贴的文件或文件夹", "info");
      return;
    }
    await vault.refreshDir(targetDir);
    if (targetDir) {
      vault.expanded[targetDir] = true;
    }
    vault.refreshVcsSoon();
    void indexStore.rebuild();
    const first = pasted[0];
    if (first) {
      vault.focusedTreePath = first;
      vault.flashTreePath = first;
    }
    const where = targetDir || "项目根目录";
    ui.notify(`已粘贴 ${pasted.length} 项到 ${where}`, "success");
  } catch (err) {
    ui.notify(`粘贴失败：${err}`, "error");
  }
}
