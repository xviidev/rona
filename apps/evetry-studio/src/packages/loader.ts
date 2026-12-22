/**
 * Loader paket bawaan frontend (offline bundle & online API/CDN) dengan kontrak
 * yang 100% identik dengan `rona-core` / `rona-base/packages/`:
 * - `templates/<slug>/manifest.json` + `scene.json`
 * - `effects/visual/<slug>/manifest.json` + `shader.wgsl`
 * - `effects/audio/<slug>.json`
 * - `transitions/<slug>/manifest.json` + `shader.wgsl`
 * - `animations/<slug>.json`
 */

export type PackageFileTuple = [path: string, content: string];

export interface OnlinePackageEntry {
  path: string;
  content?: string;
  url?: string;
}

export interface OnlinePackageIndex {
  files: OnlinePackageEntry[];
}

const OFFLINE_RAW_MODULES = import.meta.glob<string>("./**/*.{json,wgsl}", {
  query: "?raw",
  import: "default",
  eager: true,
});

/**
 * Mengumpulkan seluruh paket offline bawaan aplikasi frontend yang berada
 * di dalam folder `src/packages/` menjadi array `[relativePath, content]`.
 */
export function collectOfflineBuiltinPackages(): PackageFileTuple[] {
  const files: PackageFileTuple[] = [];
  for (const [rawPath, content] of Object.entries(OFFLINE_RAW_MODULES)) {
    const normalized = rawPath.replace(/^\.\//, "");
    if (!normalized || typeof content !== "string") continue;
    files.push([normalized, content]);
  }
  return files;
}

/**
 * Mengunduh paket online dari URL indeks JSON (`{ files: [{ path, content?, url? }] }`)
 * untuk didaftarkan ke `StudioCore` via `ronaBridge.registerPackageFiles(files)`.
 */
export async function fetchOnlinePackages(
  indexUrl: string,
  signal?: AbortSignal
): Promise<PackageFileTuple[]> {
  const res = await fetch(indexUrl, { signal });
  if (!res.ok) {
    throw new Error(`Gagal memuat indeks paket online (${res.status}): ${indexUrl}`);
  }
  const index = (await res.json()) as OnlinePackageIndex;
  if (!index || !Array.isArray(index.files)) {
    return [];
  }

  const resolved = await Promise.all(
    index.files.map(async (entry): Promise<PackageFileTuple | null> => {
      if (!entry?.path) return null;
      if (typeof entry.content === "string") {
        return [entry.path, entry.content];
      }
      if (typeof entry.url === "string" && entry.url.trim().length > 0) {
        const fileUrl = new URL(entry.url, indexUrl).toString();
        const fileRes = await fetch(fileUrl, { signal });
        if (!fileRes.ok) {
          throw new Error(`Gagal memuat file paket (${fileRes.status}): ${fileUrl}`);
        }
        return [entry.path, await fileRes.text()];
      }
      return null;
    })
  );

  return resolved.filter((item): item is PackageFileTuple => item !== null);
}
