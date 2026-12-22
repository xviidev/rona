import { useEffect, useMemo, useRef, useState } from "react";
import {
  fetchFontsourceCatalog,
  importLocalFontFile,
  listCachedFontsourceKeys,
  loadFontsourceFont,
  type FontsourceCatalogItem,
} from "@/lib/fontsource";
import { ronaBridge } from "@/lib/rona-bridge";

const FALLBACK_LOCAL_FONTS = [
  "Inter",
  "sans-serif",
  "serif",
  "monospace",
  "Arial",
  "Segoe UI",
  "Georgia",
  "Times New Roman",
  "Courier New",
  "Verdana",
  "Trebuchet MS",
  "Impact",
];

interface FontPickerProps {
  value: string;
  weight?: number;
  italic?: boolean;
  onChange: (family: string) => void;
}

export function FontPicker({ value, weight = 400, italic = false, onChange }: FontPickerProps) {
  const [open, setOpen] = useState(false);
  const [tab, setTab] = useState<"local" | "fontsource">("local");
  const [query, setQuery] = useState("");
  const [systemFonts, setSystemFonts] = useState<string[]>(FALLBACK_LOCAL_FONTS);
  const [catalog, setCatalog] = useState<FontsourceCatalogItem[]>([]);
  const [cachedIds, setCachedIds] = useState<Set<string>>(new Set());
  const [loadingCatalog, setLoadingCatalog] = useState(false);
  const [loadingFontId, setLoadingFontId] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);

  // Tutup popover saat klik di luar
  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [open]);

  // Ambil daftar font sistem OS saat pertama kali dibuka
  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    ronaBridge
      .listSystemFonts()
      .then((list) => {
        if (!cancelled && Array.isArray(list) && list.length > 0) {
          setSystemFonts(list);
        }
      })
      .catch(() => {
        // fallback ke FALLBACK_LOCAL_FONTS (mis. di Web/WASM)
      });
    return () => {
      cancelled = true;
    };
  }, [open]);

  // Muat katalog Fontsource saat tab Fontsource dibuka
  useEffect(() => {
    if (!open || tab !== "fontsource") return;
    let cancelled = false;
    setErrorMsg(null);
    void listCachedFontsourceKeys().then((set) => {
      if (!cancelled) setCachedIds(set);
    });
    if (catalog.length > 0) return;
    setLoadingCatalog(true);
    fetchFontsourceCatalog()
      .then((items) => {
        if (!cancelled) setCatalog(items);
      })
      .catch((err) => {
        if (!cancelled) setErrorMsg(err instanceof Error ? err.message : "Gagal memuat katalog Fontsource");
      })
      .finally(() => {
        if (!cancelled) setLoadingCatalog(false);
      });
    return () => {
      cancelled = true;
    };
  }, [open, tab, catalog.length]);

  const filteredLocal = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = q ? systemFonts.filter((f) => f.toLowerCase().includes(q)) : systemFonts;
    return list.slice(0, 120);
  }, [systemFonts, query]);

  const filteredFontsource = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = q
      ? catalog.filter(
          (f) => f.family.toLowerCase().includes(q) || f.category.toLowerCase().includes(q)
        )
      : catalog;
    return list.slice(0, 100);
  }, [catalog, query]);

  const handleSelectFontsource = async (item: FontsourceCatalogItem) => {
    setErrorMsg(null);
    setLoadingFontId(item.id);
    try {
      await loadFontsourceFont(item, weight, italic);
      setCachedIds((prev) => new Set(prev).add(item.id));
      onChange(item.family);
      setOpen(false);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : "Gagal mengunduh font");
    } finally {
      setLoadingFontId(null);
    }
  };

  const handleImportFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    setErrorMsg(null);
    setLoadingFontId("__file__");
    try {
      const fam = await importLocalFontFile(file);
      setSystemFonts((prev) => (prev.includes(fam) ? prev : [fam, ...prev]));
      onChange(fam);
      setOpen(false);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : "Gagal memuat file font");
    } finally {
      setLoadingFontId(null);
    }
  };

  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="flex h-7 w-full cursor-pointer items-center justify-between rounded-md border border-zinc-800 bg-zinc-900 px-2 text-left text-xs text-zinc-100 transition-colors hover:border-zinc-700 hover:bg-zinc-800/80"
      >
        <span className="truncate" style={{ fontFamily: value || "sans-serif" }}>
          {value || "Inter"}
        </span>
        <svg
          className={`h-3.5 w-3.5 shrink-0 text-zinc-400 transition-transform ${open ? "rotate-180" : ""}`}
          viewBox="0 0 16 16"
          fill="none"
          stroke="currentColor"
          strokeWidth={1.6}
        >
          <path d="M4 6l4 4 4-4" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>

      <input
        ref={fileInputRef}
        type="file"
        accept=".ttf,.otf"
        onChange={handleImportFile}
        className="hidden"
      />

      {open && (
        <div className="absolute left-0 right-0 top-8 z-50 rounded-lg border border-zinc-800 bg-zinc-950 p-2 shadow-xl">
          {/* Tabs + Import TTF/OTF */}
          <div className="mb-2 flex items-center gap-1">
            <div className="grid flex-1 grid-cols-2 rounded-md border border-zinc-800 bg-zinc-900/70 p-0.5">
              <button
                type="button"
                onClick={() => setTab("local")}
                className={`cursor-pointer rounded py-1 text-[11px] font-medium transition-colors ${
                  tab === "local"
                    ? "bg-zinc-800 text-zinc-50"
                    : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                Lokal ({systemFonts.length})
              </button>
              <button
                type="button"
                onClick={() => setTab("fontsource")}
                className={`cursor-pointer rounded py-1 text-[11px] font-medium transition-colors ${
                  tab === "fontsource"
                    ? "bg-zinc-800 text-zinc-50"
                    : "text-zinc-400 hover:text-zinc-200"
                }`}
              >
                Fontsource
              </button>
            </div>
            <button
              type="button"
              title="Impor file .ttf atau .otf lokal"
              onClick={() => fileInputRef.current?.click()}
              disabled={loadingFontId === "__file__"}
              className="h-7 shrink-0 cursor-pointer rounded-md border border-zinc-800 bg-zinc-900 px-2 text-[10px] text-zinc-300 transition-colors hover:border-zinc-700 hover:bg-zinc-800 hover:text-zinc-50"
            >
              + TTF
            </button>
          </div>

          {/* Search box */}
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={tab === "local" ? "Cari font lokal..." : "Cari 1.500+ Fontsource..."}
            autoFocus
            className="mb-2 h-7 w-full rounded-md border border-zinc-800 bg-zinc-900 px-2 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-zinc-600 focus:outline-none"
          />

          {errorMsg && (
            <div className="mb-1.5 rounded border border-zinc-700 bg-zinc-900 px-2 py-1 text-[10px] text-zinc-300">
              {errorMsg}
            </div>
          )}

          {/* List */}
          <div className="max-h-56 overflow-y-auto pr-0.5">
            {tab === "local" ? (
              filteredLocal.length === 0 ? (
                <p className="py-4 text-center text-[11px] text-zinc-500">Font tidak ditemukan</p>
              ) : (
                filteredLocal.map((fam) => {
                  const active = fam.toLowerCase() === (value || "").toLowerCase();
                  return (
                    <button
                      key={fam}
                      type="button"
                      onClick={() => {
                        onChange(fam);
                        setOpen(false);
                      }}
                      className={`flex w-full cursor-pointer items-center justify-between rounded px-2 py-1.5 text-left text-xs transition-colors ${
                        active
                          ? "bg-zinc-800 text-zinc-50"
                          : "text-zinc-300 hover:bg-zinc-900 hover:text-zinc-100"
                      }`}
                    >
                      <span className="truncate" style={{ fontFamily: fam }}>
                        {fam}
                      </span>
                      {active && <span className="text-[10px] text-zinc-400">Aktif</span>}
                    </button>
                  );
                })
              )
            ) : loadingCatalog ? (
              <p className="py-4 text-center text-[11px] text-zinc-400">Memuat katalog Fontsource...</p>
            ) : filteredFontsource.length === 0 ? (
              <p className="py-4 text-center text-[11px] text-zinc-500">Font tidak ditemukan</p>
            ) : (
              filteredFontsource.map((item) => {
                const active = item.family.toLowerCase() === (value || "").toLowerCase();
                const isDownloading = loadingFontId === item.id;
                const isCached = cachedIds.has(item.id);
                return (
                  <button
                    key={item.id}
                    type="button"
                    disabled={loadingFontId !== null}
                    onClick={() => void handleSelectFontsource(item)}
                    className={`flex w-full cursor-pointer items-center justify-between gap-2 rounded px-2 py-1.5 text-left text-xs transition-colors ${
                      active
                        ? "bg-zinc-800 text-zinc-50"
                        : "text-zinc-300 hover:bg-zinc-900 hover:text-zinc-100"
                    }`}
                  >
                    <span className="truncate">{item.family}</span>
                    <span className="shrink-0 text-[10px] text-zinc-500">
                      {isDownloading ? "Unduh..." : isCached ? "Tersimpan" : item.category}
                    </span>
                  </button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}
