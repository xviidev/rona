import { ronaBridge } from "./rona-bridge";
import type { FontPackageDescriptor, StudioState } from "./rona-types";

/**
 * Manifest per package (`package.json`) untuk ekosistem multi-package Evetry Studio / Rona Engine.
 * Dapat di-host di registry resmi (`https://packages.studio.evetry.com/...`), CDN pihak ketiga,
 * atau diimpor dari folder/arsip lokal — 100% seragam tanpa menyentuh Tauri.
 */
export interface PackageManifest {
  id: string;
  name: string;
  version: string;
  namespace: string;
  author?: string;
  description?: string;
  homepage?: string;
  license?: string;
  /** Daftar path file relatif terhadap root package (JSON/WGSL). */
  files: string[];
}

/** Entri ringkas di dalam katalog multi-package (`registry.json`). */
export interface PackageRegistryEntry {
  id: string;
  name: string;
  version: string;
  namespace: string;
  author?: string;
  description?: string;
  category?: string;
  official?: boolean;
  /** URL ke `package.json` milik package ini (relatif terhadap `registry.json` atau URL penuh). */
  manifest_url: string;
}

/** Struktur katalog registry (`registry.json`, mis. `https://packages.studio.evetry.com/registry.json`). */
export interface PackageRegistryCatalog {
  name?: string;
  updated_at?: string;
  packages: PackageRegistryEntry[];
}

/** Rekaman package yang tersimpan permanen di IndexedDB browser/WebView. */
export interface InstalledPackageRecord {
  id: string;
  manifest: PackageManifest;
  sourceUrl: string | null;
  enabled: boolean;
  installedAt: string;
  updatedAt: string;
  /** File teks/JSON/WGSL siap kirim ke `ronaBridge.registerPackageFiles`. */
  files: [string, string][];
  /** Cache biner font (`.woff2`/`.ttf`/`.otf`) keyed oleh path relatif/URL `src` agar jalan 100% offline. */
  fontBlobs: Record<string, ArrayBuffer>;
}

export interface InstallPackageOptions {
  /** Paksa unduh ulang meski `version` sama dengan cache lokal. */
  force?: boolean;
}

export interface InstallPackageResult {
  record: InstalledPackageRecord;
  fromCache: boolean;
  state: StudioState | null;
}

export const DEFAULT_OFFICIAL_REGISTRY_URL = "https://packages.studio.evetry.com/registry.json";

const DB_NAME = "evetry-studio-packages";
const DB_VERSION = 1;
const STORE_NAME = "packages";

const loadedFontFaceKeys = new Set<string>();

function openPackagesDb(): Promise<IDBDatabase | null> {
  if (typeof indexedDB === "undefined") {
    return Promise.resolve(null);
  }
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB_NAME, DB_VERSION);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(STORE_NAME)) {
        db.createObjectStore(STORE_NAME, { keyPath: "id" });
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error ?? new Error("Gagal membuka IndexedDB packages"));
  });
}

async function idbGet(id: string): Promise<InstalledPackageRecord | null> {
  const db = await openPackagesDb();
  if (!db) return null;
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, "readonly");
    const req = tx.objectStore(STORE_NAME).get(id);
    req.onsuccess = () => resolve((req.result as InstalledPackageRecord | undefined) ?? null);
    req.onerror = () => reject(req.error ?? new Error("Gagal membaca cache package"));
  });
}

async function idbGetAll(): Promise<InstalledPackageRecord[]> {
  const db = await openPackagesDb();
  if (!db) return [];
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, "readonly");
    const req = tx.objectStore(STORE_NAME).getAll();
    req.onsuccess = () => resolve((req.result as InstalledPackageRecord[] | undefined) ?? []);
    req.onerror = () => reject(req.error ?? new Error("Gagal membaca daftar cache package"));
  });
}

async function idbPut(record: InstalledPackageRecord): Promise<void> {
  const db = await openPackagesDb();
  if (!db) return;
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, "readwrite");
    tx.objectStore(STORE_NAME).put(record);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error ?? new Error("Gagal menyimpan cache package"));
  });
}

async function idbDelete(id: string): Promise<void> {
  const db = await openPackagesDb();
  if (!db) return;
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, "readwrite");
    tx.objectStore(STORE_NAME).delete(id);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error ?? new Error("Gagal menghapus cache package"));
  });
}

function resolveRelativeUrl(baseUrl: string, rel: string): string {
  if (/^https?:\/\//i.test(rel) || rel.startsWith("data:") || rel.startsWith("blob:")) {
    return rel;
  }
  return new URL(rel.replace(/^\/+/, ""), baseUrl).toString();
}

function normalizeRelPath(raw: string): string {
  return raw.replace(/\\/g, "/").replace(/^\.\//, "").replace(/^\/+/, "");
}

function extractFontDescriptorsFromFiles(files: [string, string][]): FontPackageDescriptor[] {
  const out: FontPackageDescriptor[] = [];
  for (const [path, content] of files) {
    const norm = normalizeRelPath(path);
    if ((norm.startsWith("fonts/") || norm.includes("/fonts/")) && norm.endsWith(".json")) {
      try {
        const parsed = JSON.parse(content) as FontPackageDescriptor;
        if (parsed && typeof parsed.family === "string" && parsed.family.trim()) {
          out.push(parsed);
        }
      } catch {
        // Abaikan JSON font yang tidak valid; validasi utama tetap dilaporkan oleh rona-core.
      }
    }
  }
  return out;
}

/**
 * Mendaftarkan paket font (`FontPackageDescriptor`) ke `document.fonts`
 * dari cache biner IndexedDB (offline) maupun URL jarak jauh.
 */
export async function loadFontPackagesIntoDocument(
  fonts: FontPackageDescriptor[],
  baseUrl?: string | null,
  cachedBlobs?: Record<string, ArrayBuffer>
): Promise<number> {
  if (typeof document === "undefined" || typeof FontFace === "undefined" || !document.fonts) {
    return 0;
  }
  let loaded = 0;
  for (const font of fonts) {
    if (!font.files?.length) continue;
    for (const file of font.files) {
      const key = `${font.family}::${file.weight ?? 400}::${file.italic ? "italic" : "normal"}::${file.src}`;
      if (loadedFontFaceKeys.has(key)) continue;
      try {
        const normSrc = normalizeRelPath(file.src);
        const blobBuf = cachedBlobs?.[file.src] ?? cachedBlobs?.[normSrc];
        let source: string | ArrayBuffer;
        if (blobBuf) {
          source = blobBuf.slice(0);
        } else if (baseUrl) {
          const url = resolveRelativeUrl(baseUrl, file.src);
          source = file.format ? `url("${url}") format("${file.format}")` : `url("${url}")`;
        } else if (/^https?:\/\//i.test(file.src)) {
          source = file.format ? `url("${file.src}") format("${file.format}")` : `url("${file.src}")`;
        } else {
          continue;
        }
        const face = new FontFace(font.family, source, {
          weight: String(file.weight ?? 400),
          style: file.italic ? "italic" : "normal",
        });
        const ready = await face.load();
        document.fonts.add(ready);
        loadedFontFaceKeys.add(key);
        loaded += 1;
      } catch {
        // Jangan gagalkan pemuatan package lain jika satu berkas font gagal dimuat.
      }
    }
  }
  return loaded;
}

/** Mengambil katalog daftar package dari `registry.json` (resmi atau pihak ketiga). */
export async function fetchRegistryCatalog(
  registryUrl: string = DEFAULT_OFFICIAL_REGISTRY_URL
): Promise<PackageRegistryCatalog> {
  const res = await fetch(registryUrl, { cache: "no-cache" });
  if (!res.ok) {
    throw new Error(`Gagal memuat registry (${res.status}): ${registryUrl}`);
  }
  const data = (await res.json()) as PackageRegistryCatalog;
  const packages = Array.isArray(data.packages)
    ? data.packages.map((entry) => ({
        ...entry,
        manifest_url: resolveRelativeUrl(registryUrl, entry.manifest_url),
      }))
    : [];
  return { ...data, packages };
}

/** Mengambil seluruh package yang sudah terpasang di cache lokal IndexedDB. */
export async function listInstalledPackages(): Promise<InstalledPackageRecord[]> {
  const list = await idbGetAll();
  return list.sort((a, b) => a.manifest.name.localeCompare(b.manifest.name));
}

/**
 * Mengunduh, menyimpan permanen di IndexedDB (termasuk biner font), dan mendaftarkan
 * sebuah package dari URL `package.json`. Jika versi sama sudah ada di cache lokal,
 * tidak mengunduh ulang kecuali `options.force = true`.
 */
export async function installPackageFromUrl(
  packageJsonUrl: string,
  options: InstallPackageOptions = {}
): Promise<InstallPackageResult> {
  const manifestRes = await fetch(packageJsonUrl, { cache: "no-cache" });
  if (!manifestRes.ok) {
    throw new Error(`Gagal memuat package.json (${manifestRes.status}): ${packageJsonUrl}`);
  }
  const manifest = (await manifestRes.json()) as PackageManifest;
  if (!manifest?.id || !manifest?.version || !Array.isArray(manifest.files)) {
    throw new Error("Format package.json tidak valid (wajib memiliki id, version, dan files[])");
  }

  const existing = await idbGet(manifest.id);
  if (existing && existing.manifest.version === manifest.version && !options.force) {
    const fonts = extractFontDescriptorsFromFiles(existing.files);
    await loadFontPackagesIntoDocument(fonts, packageJsonUrl, existing.fontBlobs);
    const state = ronaBridge.isAvailable()
      ? await ronaBridge.registerPackageFiles(existing.files)
      : null;
    return { record: existing, fromCache: true, state };
  }

  const fetchedFiles: [string, string][] = [];
  for (const rawRel of manifest.files) {
    const rel = normalizeRelPath(rawRel);
    const fileUrl = resolveRelativeUrl(packageJsonUrl, rel);
    const res = await fetch(fileUrl);
    if (!res.ok) {
      throw new Error(`Gagal mengunduh file package '${rel}' (${res.status})`);
    }
    const text = await res.text();
    fetchedFiles.push([rel, text]);
  }

  // Cache biner font (`.woff2`/`.ttf`/`.otf`) yang direferensikan oleh `fonts/*.json` agar 100% offline.
  const fontDescriptors = extractFontDescriptorsFromFiles(fetchedFiles);
  const fontBlobs: Record<string, ArrayBuffer> = {};
  for (const font of fontDescriptors) {
    for (const file of font.files ?? []) {
      const key = normalizeRelPath(file.src);
      if (fontBlobs[key]) continue;
      const fontUrl = resolveRelativeUrl(packageJsonUrl, file.src);
      try {
        const res = await fetch(fontUrl);
        if (res.ok) {
          fontBlobs[key] = await res.arrayBuffer();
        }
      } catch {
        // Jika gagal unduh biner, fallback ke URL saat online.
      }
    }
  }

  const now = new Date().toISOString();
  const record: InstalledPackageRecord = {
    id: manifest.id,
    manifest,
    sourceUrl: packageJsonUrl,
    enabled: existing ? existing.enabled : true,
    installedAt: existing?.installedAt ?? now,
    updatedAt: now,
    files: fetchedFiles,
    fontBlobs,
  };

  await idbPut(record);
  await loadFontPackagesIntoDocument(fontDescriptors, packageJsonUrl, fontBlobs);

  const state =
    record.enabled && ronaBridge.isAvailable()
      ? await ronaBridge.registerPackageFiles(record.files)
      : null;

  return { record, fromCache: false, state };
}

/**
 * Memasang package lokal (mis. dari impor folder/ZIP user atau Brand Kit buatan sendiri)
 * ke IndexedDB yang sama persis dengan package online.
 */
export async function installPackageFromLocalFiles(
  manifest: PackageManifest,
  files: [string, string][],
  fontBlobs: Record<string, ArrayBuffer> = {}
): Promise<InstallPackageResult> {
  const existing = await idbGet(manifest.id);
  const now = new Date().toISOString();
  const normFiles: [string, string][] = files.map(([p, c]) => [normalizeRelPath(p), c]);
  const record: InstalledPackageRecord = {
    id: manifest.id,
    manifest,
    sourceUrl: null,
    enabled: true,
    installedAt: existing?.installedAt ?? now,
    updatedAt: now,
    files: normFiles,
    fontBlobs,
  };
  await idbPut(record);
  const fonts = extractFontDescriptorsFromFiles(normFiles);
  await loadFontPackagesIntoDocument(fonts, null, fontBlobs);
  const state = ronaBridge.isAvailable()
    ? await ronaBridge.registerPackageFiles(normFiles)
    : null;
  return { record, fromCache: false, state };
}

/** Memeriksa dan memperbarui satu package terpasang jika `version` di `sourceUrl` naik. */
export async function updateInstalledPackage(packageId: string): Promise<InstallPackageResult | null> {
  const existing = await idbGet(packageId);
  if (!existing?.sourceUrl) return null;
  return installPackageFromUrl(existing.sourceUrl, { force: false });
}

/** Mengaktifkan atau menonaktifkan package terpasang di IndexedDB. */
export async function setPackageEnabled(packageId: string, enabled: boolean): Promise<void> {
  const existing = await idbGet(packageId);
  if (!existing) return;
  existing.enabled = enabled;
  existing.updatedAt = new Date().toISOString();
  await idbPut(existing);
}

/** Menghapus package dari cache permanen IndexedDB. */
export async function uninstallPackage(packageId: string): Promise<void> {
  await idbDelete(packageId);
}

/**
 * Dipanggil sekali saat Studio boot: memuat seluruh package aktif dari IndexedDB
 * ke `ronaBridge.registerPackageFiles` & `document.fonts` tanpa satu pun request jaringan.
 */
export async function hydrateInstalledPackages(): Promise<StudioState | null> {
  try {
    const installed = await idbGetAll();
    const active = installed.filter((pkg) => pkg.enabled);
    if (active.length === 0) return null;

    const allFiles: [string, string][] = [];
    for (const pkg of active) {
      allFiles.push(...pkg.files);
      const fonts = extractFontDescriptorsFromFiles(pkg.files);
      await loadFontPackagesIntoDocument(fonts, pkg.sourceUrl, pkg.fontBlobs);
    }

    if (allFiles.length === 0 || !ronaBridge.isAvailable()) {
      return null;
    }
    return await ronaBridge.registerPackageFiles(allFiles);
  } catch {
    return null;
  }
}
