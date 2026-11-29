import { defineStore } from "pinia";
import { api } from "../ipc/tauri";
import type { PkgBatch } from "../types";

function nowStamp(): string {
  const d = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/**
 * 打包批次管理（持久化于 <工作区>/.easyide/pkg-batches.json）。
 * 支持从目录树或 Git/SVN 面板单选/多选加入指定批次，再按批次生成增量包。
 */
export const usePkgBatchStore = defineStore("pkgBatch", {
  state: () => ({
    batches: [] as PkgBatch[],
    activeId: "" as string,
    loaded: false,
  }),
  getters: {
    active(s): PkgBatch | null {
      return s.batches.find((b) => b.id === s.activeId) ?? s.batches[0] ?? null;
    },
    activeCount(): number {
      return this.active?.files.length ?? 0;
    },
  },
  actions: {
    async load(force = false) {
      if (this.loaded && !force) return;
      try {
        this.batches = await api.pkgBatchesList();
      } catch {
        this.batches = [];
      }
      if (!this.activeId || !this.batches.some((b) => b.id === this.activeId)) {
        this.activeId = this.batches[0]?.id ?? "";
      }
      this.loaded = true;
    },
    async persist() {
      await api.pkgBatchesSave(this.batches);
    },
    select(id: string) {
      if (this.batches.some((b) => b.id === id)) this.activeId = id;
    },
    async createBatch(name: string, initialFiles: string[] = []): Promise<PkgBatch> {
      await this.load();
      const stamp = nowStamp();
      const cleanName = name.trim() || `批次 ${this.batches.length + 1}`;
      const uniq = Array.from(
        new Set(initialFiles.map((f) => f.trim().replace(/\\/g, "/").replace(/^\/+|\/+$/g, "")).filter(Boolean)),
      );
      const batch: PkgBatch = {
        id: `batch-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`,
        name: cleanName,
        created: stamp,
        updated: stamp,
        files: uniq,
      };
      this.batches.unshift(batch);
      this.activeId = batch.id;
      await this.persist();
      return batch;
    },
    async addFiles(
      rawPaths: string[],
      batchId?: string,
    ): Promise<{ batch: PkgBatch; added: number; total: number }> {
      await this.load();
      const cleaned = rawPaths
        .map((p) => p.trim().replace(/\\/g, "/").replace(/^\/+|\/+$/g, ""))
        .filter(Boolean);
      let target = (batchId ? this.batches.find((b) => b.id === batchId) : this.active) ?? null;
      if (!target) {
        target = await this.createBatch("默认批次", cleaned);
        return { batch: target, added: target.files.length, total: target.files.length };
      }
      let added = 0;
      for (const p of cleaned) {
        if (!target.files.includes(p)) {
          target.files.push(p);
          added++;
        }
      }
      if (added > 0) {
        target.updated = nowStamp();
        await this.persist();
      }
      this.activeId = target.id;
      return { batch: target, added, total: target.files.length };
    },
    async removeFile(batchId: string, path: string) {
      const b = this.batches.find((x) => x.id === batchId);
      if (!b) return;
      b.files = b.files.filter((f) => f !== path);
      b.updated = nowStamp();
      await this.persist();
    },
    async clearBatch(batchId: string) {
      const b = this.batches.find((x) => x.id === batchId);
      if (!b) return;
      b.files = [];
      b.updated = nowStamp();
      await this.persist();
    },
    async renameBatch(batchId: string, name: string) {
      const b = this.batches.find((x) => x.id === batchId);
      const t = name.trim();
      if (!b || !t) return;
      b.name = t;
      b.updated = nowStamp();
      await this.persist();
    },
    async deleteBatch(batchId: string) {
      this.batches = this.batches.filter((b) => b.id !== batchId);
      if (this.activeId === batchId) {
        this.activeId = this.batches[0]?.id ?? "";
      }
      await this.persist();
    },
    reset() {
      this.batches = [];
      this.activeId = "";
      this.loaded = false;
    },
  },
});
