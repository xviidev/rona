import { ronaBridge } from "./rona-bridge";

export interface FontsourceCatalogItem {
  id: string;
  family: string;
  category: string;
  weights: number[];
  styles: string[];
  subsets: string[];
  defSubset?: string;
  variable?: boolean;
}

interface FontsourceDetailResponse {
  id: string;
  family: string;
  defSubset?: string;
  variants?: Record<
    string,
    Record<
      string,
      Record<
        string,
        {
          url?: {
            woff2?: string;
            woff?: string;
            ttf?: string;
          };
        }
      >
    >
  >;
}

const CATALOG_CACHE_KEY = "rona_fontsource_catalog_v1";
const CATALOG_TTL_MS = 24 * 60 * 60 * 1000;
const IDB_NAME = "rona_fonts_cache_v1";
const IDB_STORE = "ttf_bytes";

let catalogMemory: FontsourceCatalogItem[] | null = null;
let catalogPromise: Promise<FontsourceCatalogItem[]> | null = null;
const registeredEngineKeys = new Set<string>();
const loadedBrowserPreviews = new Set<string>();

function openFontDb(): Promise<IDBDatabase | null> {
  if (typeof indexedDB === "undefined") return Promise.resolve(null);
  return new Promise((resolve) => {
    try {
      const req = indexedDB.open(IDB_NAME, 1);
      req.onupgradeneeded = () => {
        const db = req.result;
        if (!db.objectStoreNames.contains(IDB_STORE)) {
          db.createObjectStore(IDB_STORE);
        }
      };
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
}

async function idbGet(key: string): Promise<Uint8Array | null> {
  const db = await openFontDb();
  if (!db) return null;
  return new Promise((resolve) => {
    try {
      const tx = db.transaction(IDB_STORE, "readonly");
      const req = tx.objectStore(IDB_STORE).get(key);
      req.onsuccess = () => {
        const val = req.result;
        if (val instanceof Uint8Array) resolve(val);
        else if (val instanceof ArrayBuffer) resolve(new Uint8Array(val));
        else resolve(null);
      };
      req.onerror = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
}

async function idbPut(key: string, bytes: Uint8Array): Promise<void> {
  const db = await openFontDb();
  if (!db) return;
  await new Promise<void>((resolve) => {
    try {
      const tx = db.transaction(IDB_STORE, "readwrite");
      tx.objectStore(IDB_STORE).put(bytes, key);
      tx.oncomplete = () => resolve();
      tx.onerror = () => resolve();
    } catch {
      resolve();
    }
  });
}

export async function listCachedFontsourceKeys(): Promise<Set<string>> {
  const db = await openFontDb();
  if (!db) return new Set();
  return new Promise((resolve) => {
    try {
      const tx = db.transaction(IDB_STORE, "readonly");
      const req = tx.objectStore(IDB_STORE).getAllKeys();
      req.onsuccess = () => {
        const keys = new Set<string>();
        for (const k of req.result ?? []) {
          if (typeof k === "string") {
            const id = k.split(":")[0];
            if (id) keys.add(id);
          }
        }
        resolve(keys);
      };
      req.onerror = () => resolve(new Set());
    } catch {
      resolve(new Set());
    }
  });
}

/**
 * Mengambil katalog Fontsource (`https://api.fontsource.org/v1/fonts`) dengan cache 24 jam.
 * Berjalan identik di Tauri Desktop maupun Web/WASM.
 */
export async function fetchFontsourceCatalog(): Promise<FontsourceCatalogItem[]> {
  if (catalogMemory) return catalogMemory;
  if (catalogPromise) return catalogPromise;

  catalogPromise = (async () => {
    try {
      const raw = localStorage.getItem(CATALOG_CACHE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as { ts: number; items: FontsourceCatalogItem[] };
        if (Date.now() - parsed.ts < CATALOG_TTL_MS && Array.isArray(parsed.items) && parsed.items.length > 0) {
          catalogMemory = parsed.items;
          return parsed.items;
        }
      }
    } catch {
      // ignore localStorage parse error
    }

    const res = await fetch("https://api.fontsource.org/v1/fonts");
    if (!res.ok) {
      throw new Error(`Gagal memuat katalog Fontsource (${res.status})`);
    }
    const data = (await res.json()) as FontsourceCatalogItem[];
    const items = data
      .filter((f) => f && f.id && f.family)
      .sort((a, b) => a.family.localeCompare(b.family));
    catalogMemory = items;
    try {
      localStorage.setItem(CATALOG_CACHE_KEY, JSON.stringify({ ts: Date.now(), items }));
    } catch {
      // ignore quota error
    }
    return items;
  })();

  try {
    return await catalogPromise;
  } finally {
    catalogPromise = null;
  }
}

function pickClosestWeight(available: string[], target: number): string {
  if (available.includes(String(target))) return String(target);
  let best = available[0] ?? "400";
  let bestDiff = Infinity;
  for (const w of available) {
    const n = Number(w);
    if (!Number.isFinite(n)) continue;
    const d = Math.abs(n - target);
    if (d < bestDiff) {
      bestDiff = d;
      best = w;
    }
  }
  return best;
}

async function registerBrowserFontFace(family: string, bytes: Uint8Array, weight = 400, italic = false): Promise<void> {
  if (typeof FontFace === "undefined" || typeof document === "undefined") return;
  const key = `${family}:${weight}:${italic ? "italic" : "normal"}`;
  if (loadedBrowserPreviews.has(key)) return;
  try {
    const copy = new Uint8Array(bytes.byteLength);
    copy.set(bytes);
    const face = new FontFace(family, copy.buffer, {
      weight: String(weight),
      style: italic ? "italic" : "normal",
    });
    const loaded = await face.load();
    document.fonts.add(loaded);
    loadedBrowserPreviews.add(key);
  } catch {
    // non-fatal for UI preview
  }
}

async function registerIntoEngine(cacheKey: string, bytes: Uint8Array): Promise<void> {
  if (registeredEngineKeys.has(cacheKey)) return;
  await ronaBridge.registerFontBytes(Array.from(bytes));
  registeredEngineKeys.add(cacheKey);
}

/**
 * Mengunduh varian `.ttf` Fontsource (mengutamakan cache IndexedDB), mendaftarkannya ke
 * `FontRegistry` engine Rona, dan menyiapkan preview browser.
 */
export async function loadFontsourceFont(
  item: FontsourceCatalogItem,
  weight = 400,
  italic = false
): Promise<void> {
  const styleKey = italic ? "italic" : "normal";
  const cacheKey = `${item.id}:${weight}:${styleKey}`;

  let bytes = await idbGet(cacheKey);
  if (!bytes) {
    const detailRes = await fetch(`https://api.fontsource.org/v1/fonts/${encodeURIComponent(item.id)}`);
    if (!detailRes.ok) {
      throw new Error(`Gagal memuat detail font ${item.family} (${detailRes.status})`);
    }
    const detail = (await detailRes.json()) as FontsourceDetailResponse;
    const variants = detail.variants ?? {};
    const weightKeys = Object.keys(variants);
    if (weightKeys.length === 0) {
      throw new Error(`Font ${item.family} tidak memiliki varian yang tersedia`);
    }
    const pickedWeight = pickClosestWeight(weightKeys, weight);
    const styleMap = variants[pickedWeight] ?? {};
    const pickedStyle = styleMap[styleKey] ? styleKey : styleMap.normal ? "normal" : Object.keys(styleMap)[0];
    const subsetMap = pickedStyle ? styleMap[pickedStyle] ?? {} : {};
    const pickedSubset =
      subsetMap.latin
        ? "latin"
        : detail.defSubset && subsetMap[detail.defSubset]
          ? detail.defSubset
          : Object.keys(subsetMap)[0];
    const urls = pickedSubset ? subsetMap[pickedSubset]?.url : undefined;
    const ttfUrl = urls?.ttf;
    if (!ttfUrl) {
      throw new Error(`Font ${item.family} tidak menyediakan file TTF langsung`);
    }

    const binRes = await fetch(ttfUrl);
    if (!binRes.ok) {
      throw new Error(`Gagal mengunduh TTF ${item.family} (${binRes.status})`);
    }
    const buf = await binRes.arrayBuffer();
    bytes = new Uint8Array(buf);
    await idbPut(cacheKey, bytes);
  }

  await registerIntoEngine(cacheKey, bytes);
  void registerBrowserFontFace(item.family, bytes, weight, italic);
}

/**
 * Memuat file `.ttf` / `.otf` yang dipilih pengguna dan mendaftarkannya ke engine Rona.
 */
export async function importLocalFontFile(file: File): Promise<string> {
  const buf = await file.arrayBuffer();
  const bytes = new Uint8Array(buf);
  const baseName = file.name.replace(/\.(ttf|otf|ttc)$/i, "").replace(/[-_]+/g, " ").trim() || "Custom Font";
  const cacheKey = `custom:${file.name}:${bytes.byteLength}`;
  await registerIntoEngine(cacheKey, bytes);
  void registerBrowserFontFace(baseName, bytes);
  return baseName;
}
