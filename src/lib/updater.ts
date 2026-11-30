/**
 * 自建应用发布平台（DownloadCenter v0.2）前端客户端封装（按需懒加载，零首屏 JS 占用）。
 */
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useSettingsStore } from "../stores/settings";
import { useUiStore } from "../stores/ui";

export interface UpdaterInfo {
  app_id: string;
  platform: string;
  current_version: string;
  channel: string;
  auto_check: boolean;
  cohort: number;
  base_url: string;
  install_dir: string;
  exe_name: string;
  staged_version: string | null;
}

export interface UpdateCheckResult {
  app: string;
  platform: string;
  channel: string;
  current_version: string;
  latest_version: string;
  sequence: number;
  rollout_percent: number;
  bucket: number;
  eligible: boolean;
  has_update: boolean;
  notes: string;
  published_at: string;
  total_size: number;
  files_count: number;
  installer_url: string | null;
  channel_empty: boolean;
}

export interface UpdaterProgress {
  phase: "manifest" | "reuse" | "download" | "verify" | "ready" | string;
  done: number;
  total: number;
  downloaded_bytes: number;
  reused_bytes: number;
  total_bytes: number;
  message: string;
}

export interface UpdateStageSummary {
  version: string;
  channel: string;
  downloaded_bytes: number;
  reused_bytes: number;
  total_bytes: number;
  files_count: number;
  stage_dir: string;
}

/** 缓存最近一次检查结果，供静默检查命中后在「设置 → 关于」中无缝展示 */
let cachedCheck: UpdateCheckResult | null = null;

export function getCachedUpdateCheck(): UpdateCheckResult | null {
  return cachedCheck;
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function getUpdaterInfo(): Promise<UpdaterInfo> {
  return invoke<UpdaterInfo>("updater_info");
}

export async function checkForUpdate(channel?: string): Promise<UpdateCheckResult> {
  const res = await invoke<UpdateCheckResult>("updater_check", {
    channel: channel ?? null,
  });
  cachedCheck = res;
  return res;
}

export function downloadUpdate(channel?: string): Promise<UpdateStageSummary> {
  return invoke<UpdateStageSummary>("updater_download", {
    channel: channel ?? null,
  });
}

export function applyUpdateAndRestart(): Promise<void> {
  return invoke<void>("updater_apply_and_restart");
}

export function onUpdaterProgress(
  handler: (p: UpdaterProgress) => void,
): Promise<UnlistenFn> {
  return listen<UpdaterProgress>("updater-progress", (e) => handler(e.payload));
}

/** 启动后静默检查一次灰度更新：仅命中灰度且存在新版本时弹温和提示，断网或无更新完全静默 */
export async function checkUpdatesSilently(): Promise<void> {
  const settings = useSettingsStore();
  if (settings.data.update_auto_check === false) return;
  try {
    const res = await checkForUpdate(settings.data.update_channel || "stable");
    if (!res.has_update) return;
    const ui = useUiStore();
    const grayHint = res.rollout_percent < 100 ? `（灰度 ${res.rollout_percent}%）` : "";
    ui.notify(
      `发现 EasyIDE 新版本 v${res.latest_version}${grayHint}，前往「设置 → 关于」可一键增量更新`,
      "info",
      {
        duration: 7000,
        detail: {
          title: `发现新版本 v${res.latest_version}`,
          summary: `当前 v${res.current_version} → 最新 v${res.latest_version}（通道 ${res.channel}，灰度放量 ${res.rollout_percent}%，本地分组 #${res.bucket}）。\n\n请在右上角或左下角打开「设置 → 关于」执行增量下载与重启升级。`,
          kind: "info",
          output: res.notes || "无附加更新说明",
        },
      },
    );
  } catch {
    /* 离线或服务端未就绪时静默忽略，绝不打扰编码 */
  }
}
