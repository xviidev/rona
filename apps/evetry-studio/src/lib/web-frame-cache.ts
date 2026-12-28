/**
 * Web Tier-2 (Compressed RAM Blobs) + Tier-3 (OPFS SSD Disk Cache) for Evetry Studio Web/WASM.
 * Encodes playback frames asynchronously off the main render critical path (max 1 in-flight)
 * using WebP/JPEG via OffscreenCanvas, and spills oldest LRU entries to browser OPFS storage.
 */

const MAX_RAM_BLOB_BYTES = 128 * 1024 * 1024; // 128 MB compressed WebP/JPEG (~800-1,500 frames)
const MAX_OPFS_BYTES = 1024 * 1024 * 1024; // 1 GB OPFS disk spill cache

interface RamBlobEntry {
  blob: Blob;
  lastUsed: number;
}

interface OpfsEntry {
  fileName: string;
  byteSize: number;
  lastUsed: number;
}

function coalesceFrameIndices(indices: number[], fps: number): [number, number][] {
  if (indices.length === 0) return [];
  indices.sort((a, b) => a - b);
  const fpsSafe = Math.max(1, fps);
  const out: [number, number][] = [];
  let start = indices[0];
  let end = indices[0];
  for (let i = 1; i < indices.length; i += 1) {
    const idx = indices[i];
    if (idx <= end + 1) {
      end = idx;
    } else {
      out.push([start / fpsSafe, (end + 1) / fpsSafe]);
      start = idx;
      end = idx;
    }
  }
  out.push([start / fpsSafe, (end + 1) / fpsSafe]);
  return out;
}

export function mergeCacheTimeRanges(
  a: [number, number][],
  b: [number, number][]
): [number, number][] {
  const combined = [...a, ...b];
  if (combined.length === 0) return [];
  combined.sort((x, y) => x[0] - y[0]);
  const out: [number, number][] = [combined[0]];
  for (let i = 1; i < combined.length; i += 1) {
    const seg = combined[i];
    const last = out[out.length - 1];
    if (seg[0] <= last[1] + 0.002) {
      last[1] = Math.max(last[1], seg[1]);
    } else {
      out.push([seg[0], seg[1]]);
    }
  }
  return out;
}

class WebHybridFrameCache {
  private revision = 0;
  private width = 0;
  private height = 0;
  private ramEntries = new Map<number, RamBlobEntry>();
  private ramBytes = 0;
  private opfsEntries = new Map<number, OpfsEntry>();
  private opfsBytes = 0;
  private useCounter = 0;
  private captureInFlight = false;
  private opfsDirPromise: Promise<FileSystemDirectoryHandle | null> | null = null;

  private getOpfsDir(): Promise<FileSystemDirectoryHandle | null> {
    if (!this.opfsDirPromise) {
      this.opfsDirPromise = (async () => {
        try {
          if (typeof navigator === "undefined" || !navigator.storage?.getDirectory) {
            return null;
          }
          const root = await navigator.storage.getDirectory();
          return await root.getDirectoryHandle("evetry-frame-cache", { create: true });
        } catch {
          return null;
        }
      })();
    }
    return this.opfsDirPromise;
  }

  syncKey(revision: number, width: number, height: number): void {
    if (this.revision === revision && this.width === width && this.height === height) {
      return;
    }
    this.clear();
    this.revision = revision;
    this.width = width;
    this.height = height;
  }

  clear(): void {
    this.ramEntries.clear();
    this.ramBytes = 0;
    const oldOpfs = Array.from(this.opfsEntries.values());
    this.opfsEntries.clear();
    this.opfsBytes = 0;
    if (oldOpfs.length > 0) {
      void this.getOpfsDir().then((dir) => {
        if (!dir) return;
        for (const item of oldOpfs) {
          void dir.removeEntry(item.fileName).catch(() => {});
        }
      });
    }
  }

  hasFrame(frameIdx: number, revision: number, width: number, height: number): boolean {
    if (this.revision !== revision || this.width !== width || this.height !== height) {
      return false;
    }
    return this.ramEntries.has(frameIdx) || this.opfsEntries.has(frameIdx);
  }

  /**
   * Non-blocking async capture of the WebGPU canvas into Compressed RAM -> OPFS spill.
   * At most 1 capture runs in flight so 60 FPS playback is never stalled.
   */
  captureCanvasAsync(
    canvas: HTMLCanvasElement,
    frameIdx: number,
    revision: number,
    width: number,
    height: number
  ): void {
    this.syncKey(revision, width, height);
    if (this.captureInFlight || this.hasFrame(frameIdx, revision, width, height)) {
      return;
    }
    if (typeof OffscreenCanvas === "undefined") {
      return;
    }
    this.captureInFlight = true;
    const targetRev = revision;
    const targetW = width;
    const targetH = height;

    void (async () => {
      try {
        const off = new OffscreenCanvas(targetW, targetH);
        const ctx = off.getContext("2d");
        if (!ctx) return;
        ctx.drawImage(canvas, 0, 0, targetW, targetH);
        const blob = await off
          .convertToBlob({ type: "image/webp", quality: 0.9 })
          .catch(() => off.convertToBlob({ type: "image/jpeg", quality: 0.88 }));
        if (this.revision !== targetRev || this.width !== targetW || this.height !== targetH) {
          return;
        }
        await this.storeBlob(frameIdx, blob);
      } catch {
        // Ignore transient WebGPU canvas capture errors
      } finally {
        this.captureInFlight = false;
      }
    })();
  }

  private async storeBlob(frameIdx: number, blob: Blob): Promise<void> {
    this.useCounter += 1;
    const prev = this.ramEntries.get(frameIdx);
    if (prev) {
      this.ramBytes = Math.max(0, this.ramBytes - prev.blob.size);
    }
    this.ramEntries.set(frameIdx, { blob, lastUsed: this.useCounter });
    this.ramBytes += blob.size;

    while (this.ramBytes > MAX_RAM_BLOB_BYTES && this.ramEntries.size > 1) {
      let oldestKey: number | null = null;
      let oldestTick = Infinity;
      for (const [k, v] of this.ramEntries) {
        if (k !== frameIdx && v.lastUsed < oldestTick) {
          oldestTick = v.lastUsed;
          oldestKey = k;
        }
      }
      if (oldestKey === null) break;
      const evicted = this.ramEntries.get(oldestKey);
      this.ramEntries.delete(oldestKey);
      if (evicted) {
        this.ramBytes = Math.max(0, this.ramBytes - evicted.blob.size);
        await this.spillToOpfs(oldestKey, evicted.blob, evicted.lastUsed);
      }
    }
  }

  private async spillToOpfs(frameIdx: number, blob: Blob, lastUsed: number): Promise<void> {
    const dir = await this.getOpfsDir();
    if (!dir) return;
    const fileName = `r${this.revision}_f${frameIdx}.webp`;
    try {
      const handle = await dir.getFileHandle(fileName, { create: true });
      const writable = await handle.createWritable();
      await writable.write(blob);
      await writable.close();
      const prev = this.opfsEntries.get(frameIdx);
      if (prev) {
        this.opfsBytes = Math.max(0, this.opfsBytes - prev.byteSize);
      }
      this.opfsEntries.set(frameIdx, { fileName, byteSize: blob.size, lastUsed });
      this.opfsBytes += blob.size;

      while (this.opfsBytes > MAX_OPFS_BYTES && this.opfsEntries.size > 1) {
        let oldestKey: number | null = null;
        let oldestTick = Infinity;
        for (const [k, v] of this.opfsEntries) {
          if (k !== frameIdx && v.lastUsed < oldestTick) {
            oldestTick = v.lastUsed;
            oldestKey = k;
          }
        }
        if (oldestKey === null) break;
        const removed = this.opfsEntries.get(oldestKey);
        this.opfsEntries.delete(oldestKey);
        if (removed) {
          this.opfsBytes = Math.max(0, this.opfsBytes - removed.byteSize);
          await dir.removeEntry(removed.fileName).catch(() => {});
        }
      }
    } catch {
      // OPFS quota or write error — skip silently
    }
  }

  async tryHydrateRgba(
    frameIdx: number,
    revision: number,
    width: number,
    height: number
  ): Promise<Uint8Array | null> {
    if (this.revision !== revision || this.width !== width || this.height !== height) {
      return null;
    }
    if (typeof OffscreenCanvas === "undefined" || typeof createImageBitmap === "undefined") {
      return null;
    }
    let blob: Blob | null = null;
    this.useCounter += 1;
    const ramHit = this.ramEntries.get(frameIdx);
    if (ramHit) {
      ramHit.lastUsed = this.useCounter;
      blob = ramHit.blob;
    } else {
      const opfsHit = this.opfsEntries.get(frameIdx);
      if (opfsHit) {
        opfsHit.lastUsed = this.useCounter;
        try {
          const dir = await this.getOpfsDir();
          if (dir) {
            const handle = await dir.getFileHandle(opfsHit.fileName);
            blob = await handle.getFile();
          }
        } catch {
          blob = null;
        }
      }
    }
    if (!blob) return null;

    try {
      const bmp = await createImageBitmap(blob);
      const off = new OffscreenCanvas(width, height);
      const ctx = off.getContext("2d");
      if (!ctx) {
        bmp.close();
        return null;
      }
      ctx.drawImage(bmp, 0, 0, width, height);
      bmp.close();
      const img = ctx.getImageData(0, 0, width, height);
      return new Uint8Array(img.data.buffer, img.data.byteOffset, img.data.byteLength);
    } catch {
      return null;
    }
  }

  getRamRanges(fps: number, revision: number): [number, number][] {
    if (this.revision !== revision || this.ramEntries.size === 0) return [];
    return coalesceFrameIndices(Array.from(this.ramEntries.keys()), fps);
  }

  getDiskRanges(fps: number, revision: number): [number, number][] {
    if (this.revision !== revision || this.opfsEntries.size === 0) return [];
    return coalesceFrameIndices(Array.from(this.opfsEntries.keys()), fps);
  }
}

export const webHybridFrameCache = new WebHybridFrameCache();
