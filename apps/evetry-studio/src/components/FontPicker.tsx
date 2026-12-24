import { useEffect, useMemo, useRef, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { ArrowDown01Icon, FolderOpenIcon } from "@hugeicons/core-free-icons";
import { Button, IconButton } from "@/components/ui/button";
import { Tooltip } from "@/components/ui/tooltip";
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
  "Outfit",
  "Space Grotesk",
  "JetBrains Mono",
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
  placeholder?: string;
  onChange: (family: string, availableWeights?: number[]) => void;
}

export function FontPicker({
  value,
  weight = 400,
  italic = false,
  placeholder = "Select font",
  onChange,
}: FontPickerProps) {
  const [open, setOpen] = useState(false);
  const [tab, setTab] = useState<"local" | "online">("local");
  const [query, setQuery] = useState("");
  const [systemFonts, setSystemFonts] = useState<string[]>(FALLBACK_LOCAL_FONTS);
  const [catalog, setCatalog] = useState<FontsourceCatalogItem[]>([]);
  const [cachedIds, setCachedIds] = useState<Set<string>>(new Set());
  const [loadingCatalog, setLoadingCatalog] = useState(false);
  const [loadingFontId, setLoadingFontId] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);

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
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [open]);

  useEffect(() => {
    if (!open || tab !== "online") return;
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
        if (!cancelled) {
          setErrorMsg(err instanceof Error ? err.message : "Failed to load online font catalog");
        }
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

  const filteredOnline = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = q
      ? catalog.filter(
          (f) => f.family.toLowerCase().includes(q) || f.category.toLowerCase().includes(q)
        )
      : catalog;
    return list.slice(0, 100);
  }, [catalog, query]);

  const handleSelectOnline = async (item: FontsourceCatalogItem) => {
    setErrorMsg(null);
    setLoadingFontId(item.id);
    try {
      await loadFontsourceFont(item, weight, italic);
      setCachedIds((prev) => new Set(prev).add(item.id));
      onChange(item.family, item.weights);
      setOpen(false);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : "Failed to download font");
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
      setErrorMsg(err instanceof Error ? err.message : "Failed to import font file");
    } finally {
      setLoadingFontId(null);
    }
  };

  return (
    <div ref={rootRef} className="relative w-full">
      <Button
        variant="secondary"
        size="sm"
        onClick={() => setOpen((v) => !v)}
        className="flex h-7 w-full items-center justify-between rounded-[6px] border border-[#23232a] bg-[#141418] px-2.5 text-left text-[12px] font-normal text-[#fafafa] hover:border-[#32323b] hover:bg-[#1a1a20]"
      >
        <span className="truncate" style={{ fontFamily: value || "sans-serif" }}>
          {value || placeholder}
        </span>
        <HugeiconsIcon
          icon={ArrowDown01Icon}
          size={12}
          strokeWidth={1.8}
          className={`shrink-0 text-[#8a8a93] transition-transform ${open ? "rotate-180" : ""}`}
        />
      </Button>

      <input
        ref={fileInputRef}
        type="file"
        accept=".ttf,.otf"
        onChange={handleImportFile}
        className="hidden"
      />

      {open && (
        <div className="absolute left-0 right-0 top-8 z-50 rounded-[8px] border border-[#27272f] bg-[#111115] p-2 shadow-xl">
          {/* Tabs: Local & Online + Import TTF/OTF Icon */}
          <div className="mb-2 flex items-center gap-1">
            <div className="grid flex-1 grid-cols-2 rounded-[6px] border border-[#23232a] bg-[#16161c] p-0.5">
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setTab("local")}
                className={`h-6 w-full justify-center rounded-[4px] px-1.5 text-[11px] font-medium ${
                  tab === "local"
                    ? "bg-[#26262f] text-[#fafafa]"
                    : "text-[#8a8a93] hover:text-[#e4e4e7]"
                }`}
              >
                Local ({systemFonts.length})
              </Button>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setTab("online")}
                className={`h-6 w-full justify-center rounded-[4px] px-1.5 text-[11px] font-medium ${
                  tab === "online"
                    ? "bg-[#26262f] text-[#fafafa]"
                    : "text-[#8a8a93] hover:text-[#e4e4e7]"
                }`}
              >
                Online
              </Button>
            </div>
            <Tooltip label="Import .ttf / .otf font">
              <IconButton
                size="sm"
                disabled={loadingFontId === "__file__"}
                onClick={() => fileInputRef.current?.click()}
                aria-label="Import .ttf / .otf font"
                className="h-7 w-7 shrink-0 border border-[#23232a] bg-[#16161c]"
              >
                <HugeiconsIcon icon={FolderOpenIcon} size={13} strokeWidth={1.8} />
              </IconButton>
            </Tooltip>
          </div>

          {/* Search box */}
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={tab === "local" ? "Search local fonts..." : "Search online fonts..."}
            autoFocus
            className="mb-2 h-7 w-full rounded-[6px] border border-[#23232a] bg-[#16161c] px-2 text-[11.5px] text-[#fafafa] placeholder:text-[#63636e] focus:border-white/30 focus:outline-none"
          />

          {errorMsg && (
            <div className="mb-1.5 rounded border border-red-500/30 bg-red-950/30 px-2 py-1 text-[10.5px] text-red-300">
              {errorMsg}
            </div>
          )}

          {/* List */}
          <div className="max-h-56 overflow-y-auto pr-0.5">
            {tab === "local" ? (
              filteredLocal.length === 0 ? (
                <p className="py-4 text-center text-[11px] text-[#71717a]">No fonts found</p>
              ) : (
                filteredLocal.map((fam) => {
                  const active = fam.toLowerCase() === (value || "").toLowerCase();
                  return (
                    <Button
                      key={fam}
                      variant="ghost"
                      size="sm"
                      onClick={() => {
                        onChange(fam);
                        setOpen(false);
                      }}
                      className={`flex h-7 w-full items-center justify-between rounded-[5px] px-2 text-left text-[12px] font-normal ${
                        active
                          ? "bg-[#26262f] text-[#fafafa]"
                          : "text-[#d4d4d8] hover:bg-[#1a1a22] hover:text-[#fafafa]"
                      }`}
                    >
                      <span className="truncate" style={{ fontFamily: fam }}>
                        {fam}
                      </span>
                      {active && <span className="text-[10px] text-[#8a8a93]">Active</span>}
                    </Button>
                  );
                })
              )
            ) : loadingCatalog ? (
              <p className="py-4 text-center text-[11px] text-[#71717a]">Loading online fonts...</p>
            ) : filteredOnline.length === 0 ? (
              <p className="py-4 text-center text-[11px] text-[#71717a]">No fonts found</p>
            ) : (
              filteredOnline.map((item) => {
                const active = item.family.toLowerCase() === (value || "").toLowerCase();
                const isLoading = loadingFontId === item.id;
                const isCached = cachedIds.has(item.id);
                return (
                  <Button
                    key={item.id}
                    variant="ghost"
                    size="sm"
                    disabled={isLoading}
                    onClick={() => void handleSelectOnline(item)}
                    className={`flex h-7 w-full items-center justify-between rounded-[5px] px-2 text-left text-[12px] font-normal ${
                      active
                        ? "bg-[#26262f] text-[#fafafa]"
                        : "text-[#d4d4d8] hover:bg-[#1a1a22] hover:text-[#fafafa]"
                    }`}
                  >
                    <span className="truncate">{item.family}</span>
                    <span className="shrink-0 text-[10px] text-[#71717a]">
                      {isLoading ? "Loading..." : active ? "Active" : isCached ? "Cached" : item.category}
                    </span>
                  </Button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}
