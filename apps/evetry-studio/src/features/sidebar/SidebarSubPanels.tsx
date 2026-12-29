import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  ArrowDown01Icon,
  ArrowRight01Icon,
  Cancel01Icon,
  Delete02Icon,
  InfoIcon,
  PlayIcon,
  SparklesIcon,
  TextAlignLeftIcon,
  TextWrapIcon,
} from "@hugeicons/core-free-icons";
import { CodeScriptEditor } from "@/components/CodeScriptEditor";
import { formatJavaScript } from "@/lib/format-js";
import { ConsoleLogRow } from "./ConsoleOutput";
import { Button, IconButton, PillToggle, SubtleButton } from "@/components/ui/button";
import { RonaCheckbox } from "@/components/ui/checkbox";
import { ColorPickerRow } from "@/components/ui/color-picker";
import { Input } from "@/components/ui/input";
import { PanelContent, PanelEmptyState, PanelHeaderTabs, PanelSearchInput, PanelTab, PanelTabs } from "@/components/ui/panel";
import { RonaSelect } from "@/components/ui/select";
import { Tooltip } from "@/components/ui/tooltip";
import { ronaBridge } from "@/lib/rona-bridge";
import type { BrandKit, ScriptCatalog, ScriptRunResult, StudioState } from "@/lib/rona-types";

const CANVAS_PRESETS = [
  { label: "16:9 HD", w: 1920, h: 1080 },
  { label: "9:16 Reels", formaLabel: "9:16 Portrait", w: 1080, h: 1920 },
  { label: "1:1 Square", w: 1080, h: 1080 },
  { label: "4:5 Feed", w: 1080, h: 1350 },
];

const SCRIPT_SNIPPETS: Array<{ label: string; desc: string; code: string; reelOnly?: boolean }> = [
  {
    label: "Log Scene",
    desc: "Inspect current time, resolution, and child count",
    reelOnly: true,
    code: [
      "// Inspect scene metrics at current playhead",
      'console.log("time:", t.toFixed(2), "size:", scene.width + "x" + scene.height);',
      'console.log("layers:", scene.children.length);',
    ].join("\n"),
  },
  {
    label: "Pulse Scale",
    desc: "Animate the first layer with a smooth sine pulse",
    reelOnly: true,
    code: [
      "// Smooth scale pulse on first layer",
      "const target = scene.children[0];",
      "if (target) {",
      "  const s = 1 + Math.sin(t * 4) * 0.08;",
      "  target.transform.scale = [s, s];",
      "}",
    ].join("\n"),
  },
  {
    label: "Smooth Rotate",
    desc: "Rotate a queried layer continuously over time",
    reelOnly: true,
    code: [
      "// Rotate layer by name or fallback to first child",
      'const el = scene.querySelector("#Title") || scene.children[0];',
      "if (el) {",
      "  el.transform.rotation = t * 30;",
      "}",
    ].join("\n"),
  },
  {
    label: "Fade In",
    desc: "Ease opacity from 0 to 1 over the first second",
    reelOnly: true,
    code: [
      "// Ease-out fade in over 1.0s",
      "const el = scene.children[0];",
      "if (el) {",
      "  el.opacity = ease.outCubic(Math.min(1, t / 1.0));",
      "}",
    ].join("\n"),
  },
  {
    label: "Input Variable",
    desc: "Bind a scene.inputs value to a text layer",
    code: [
      "// Read parametric variable from Data tab",
      'const headline = inputs.title_text ?? "Evetry Studio";',
      'const el = scene.querySelector("#Title");',
      "if (el) el.text = String(headline);",
    ].join("\n"),
  },
  {
    label: "Create Node",
    desc: "Spawn a procedural shape node dynamically",
    code: [
      "// Spawn a procedural badge rectangle",
      'const badge = scene.createNode("rect", "AutoBadge");',
      "badge.frame.x = 64;",
      "badge.frame.y = 64;",
      "badge.frame.width = 240;",
      "badge.frame.height = 64;",
    ].join("\n"),
  },
];

export function TemplatesPanel({
  mode,
  state,
  onApplyTemplate,
}: {
  mode: "forma" | "reel";
  state: StudioState | null;
  onApplyTemplate: (templateId: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState("all");

  const modeTemplates = useMemo(() => {
    const all = state?.templates ?? [];
    return all.filter((tpl) => {
      const m = (tpl.mode ?? "").trim().toLowerCase();
      if (!m || m === "both") return true;
      return m === mode;
    });
  }, [state?.templates, mode]);

  const categories = useMemo(() => {
    const cats = new Set<string>();
    for (const tpl of modeTemplates) {
      if (tpl.category) cats.add(tpl.category);
    }
    return ["all", ...Array.from(cats)];
  }, [modeTemplates]);

  useEffect(() => {
    if (category !== "all" && !categories.includes(category)) {
      setCategory("all");
    }
  }, [categories, category]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return modeTemplates.filter((tpl) => {
      if (category !== "all" && tpl.category !== category) return false;
      if (
        q &&
        !tpl.name.toLowerCase().includes(q) &&
        !tpl.category.toLowerCase().includes(q) &&
        !(tpl.description ?? "").toLowerCase().includes(q) &&
        !tpl.id.toLowerCase().includes(q)
      ) {
        return false;
      }
      return true;
    });
  }, [modeTemplates, query, category]);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <PanelHeaderTabs
        header={
          <PanelSearchInput
            value={query}
            onChange={setQuery}
            placeholder="Search templates..."
          />
        }
        tabs={
          <PanelTabs>
            {categories.map((cat) => (
              <PanelTab
                key={cat}
                label={cat === "all" ? "All" : cat}
                active={category === cat}
                onClick={() => setCategory(cat)}
              />
            ))}
          </PanelTabs>
        }
      />

      <PanelContent innerClassName="space-y-2">
        {filtered.length === 0 ? (
          <PanelEmptyState>
            {modeTemplates.length === 0
              ? `No ${mode === "reel" ? "Reel" : "Forma"} templates available.`
              : "No templates match the current filter."}
          </PanelEmptyState>
        ) : (
          <div className="grid grid-cols-2 gap-2">
            {filtered.map((tpl) => {
              const aspect = tpl.width > 0 && tpl.height > 0 ? tpl.width / tpl.height : 16 / 9;
              const thumbW = aspect >= 1 ? 56 : Math.max(24, Math.round(44 * aspect));
              const thumbH = aspect >= 1 ? Math.max(24, Math.round(56 / aspect)) : 44;
              const modeBadge =
                tpl.mode === "reel" ? "Reel" : tpl.mode === "forma" ? "Forma" : "Blank";

              return (
                <button
                  key={tpl.id}
                  type="button"
                  onClick={() => onApplyTemplate(tpl.id)}
                  title={tpl.description || `${tpl.name} (${tpl.width}×${tpl.height})`}
                  className="group flex cursor-pointer flex-col overflow-hidden rounded-[7px] border border-[#23232a] bg-[#141418] text-left transition-colors hover:border-[#3a3a46] hover:bg-[#1a1a20]"
                >
                  <div className="relative flex h-[64px] w-full items-center justify-center overflow-hidden border-b border-[#1e1e24] bg-[#0e0e12]">
                    {tpl.thumbnail ? (
                      <img
                        src={tpl.thumbnail}
                        alt={tpl.name}
                        className="h-full w-full object-cover"
                      />
                    ) : (
                      <div
                        style={{ width: thumbW, height: thumbH }}
                        className="flex items-center justify-center rounded-[3px] border border-[#2d2d36] bg-[#18181f] text-[9px] font-medium text-[#71717a] transition-colors group-hover:border-[#52525b] group-hover:text-[#a1a1aa]"
                      >
                        {tpl.width}×{tpl.height}
                      </div>
                    )}
                    <span className="pointer-events-none absolute right-1.5 top-1 rounded border border-[#23232a] bg-[#0e0e12]/85 px-1 py-[1px] text-[8.5px] font-medium text-[#a1a1aa]">
                      {modeBadge}
                    </span>
                  </div>
                  <div className="space-y-0.5 px-2 py-1.5">
                    <div className="truncate text-[11px] font-medium text-[#e4e4e7] group-hover:text-[#fafafa]">
                      {tpl.name}
                    </div>
                    <div className="mono truncate text-[9.5px] text-[#71717a]">
                      {tpl.category}
                      {mode === "reel" ? ` · ${tpl.duration}s` : ""}
                    </div>
                  </div>
                </button>
              );
            })}
          </div>
        )}
      </PanelContent>
    </div>
  );
}

export function BrandKitPanel({
  state,
  onApplyBrandColor,
  onSaveBrandKit,
}: {
  state: StudioState | null;
  onApplyBrandColor: (hex: string) => void;
  onSaveBrandKit?: (kit: BrandKit) => void;
}) {
  const brand = state?.brand_kit;
  const [brandName, setBrandName] = useState(brand?.brand_name ?? "Brand Kit");
  const [fontFamily, setFontFamily] = useState(brand?.font_family ?? "Inter");
  const [colors, setColors] = useState<string[]>(brand?.colors ?? []);
  const [newColor, setNewColor] = useState("#fafafa");
  const [editing, setEditing] = useState(false);

  useEffect(() => {
    if (!brand) return;
    setBrandName(brand.brand_name);
    setFontFamily(brand.font_family);
    setColors(brand.colors);
  }, [brand]);

  const commitBrand = (next: Partial<BrandKit>) => {
    const merged: BrandKit = {
      brand_name: (next.brand_name ?? brandName).trim() || "Brand Kit",
      font_family: (next.font_family ?? fontFamily).trim() || "Inter",
      colors: next.colors ?? colors,
    };
    setBrandName(merged.brand_name);
    setFontFamily(merged.font_family);
    setColors(merged.colors);
    onSaveBrandKit?.(merged);
  };

  const handleAddColor = () => {
    const normalized = newColor.trim().toUpperCase();
    if (!/^#[0-9A-F]{6}$/.test(normalized)) return;
    if (colors.some((c) => c.toUpperCase() === normalized)) return;
    commitBrand({ colors: [...colors, normalized] });
  };

  const handleRemoveColor = (hex: string) => {
    commitBrand({ colors: colors.filter((c) => c !== hex) });
  };

  return (
    <PanelContent innerClassName="space-y-3">
      <div className="flex items-center justify-between gap-2">
        <div className="min-w-0">
          <div className="truncate text-xs font-medium text-[#f4f4f5]">{brandName}</div>
          <div className="mono truncate text-[10px] text-[#71717a]">Font · {fontFamily}</div>
        </div>
        {onSaveBrandKit && (
          <SubtleButton onClick={() => setEditing((v) => !v)} className="h-6 px-2 text-[10.5px]">
            {editing ? "Done" : "Edit"}
          </SubtleButton>
        )}
      </div>

      {editing && onSaveBrandKit && (
        <div className="space-y-2 rounded-[6px] border border-[#1f1f25] bg-[#151519] p-2.5">
          <div className="space-y-1">
            <label className="text-[10px] text-[#7e7e88]">Brand Name</label>
            <Input
              value={brandName}
              onChange={(e) => setBrandName(e.target.value)}
              onBlur={() => commitBrand({ brand_name: brandName })}
              placeholder="Brand name"
              className="h-7 text-[11.5px]"
            />
          </div>
          <div className="space-y-1">
            <label className="text-[10px] text-[#7e7e88]">Primary Font</label>
            <Input
              value={fontFamily}
              onChange={(e) => setFontFamily(e.target.value)}
              onBlur={() => commitBrand({ font_family: fontFamily })}
              placeholder="Inter"
              className="h-7 text-[11.5px]"
            />
          </div>
          <div className="space-y-1.5 pt-1">
            <ColorPickerRow
              label="New Color"
              value={newColor}
              onChange={setNewColor}
            />
            <Button
              variant="subtle"
              onClick={handleAddColor}
              className="h-7 w-full text-[11px]"
            >
              Add Swatch
            </Button>
          </div>
        </div>
      )}

      {colors.length === 0 ? (
        <PanelEmptyState>No brand colors yet.</PanelEmptyState>
      ) : (
        <div className="grid grid-cols-3 gap-2">
          {colors.map((hex) => (
            <div key={hex} className="group relative">
              <Tooltip label={`Apply ${hex} to selected layer`}>
                <Button
                  variant="default"
                  onClick={() => onApplyBrandColor(hex)}
                  className="h-auto w-full flex-col items-center gap-1 rounded-[6px] border-[#1f1f25] bg-[#151519] p-1.5 font-normal data-[hovered]:border-[#32323b] data-[hovered]:bg-[#1a1a20]"
                >
                  <span className="h-7 w-full rounded-[4px]" style={{ background: hex }} />
                  <span className="mono text-[9px] text-[#7e7e88]">{hex}</span>
                </Button>
              </Tooltip>
              {editing && onSaveBrandKit && (
                <button
                  type="button"
                  title={`Remove ${hex}`}
                  onClick={() => handleRemoveColor(hex)}
                  className="absolute -right-1 -top-1 flex h-4 w-4 cursor-pointer items-center justify-center rounded-full border border-[#2a2a33] bg-[#141418] text-[#a1a1aa] hover:border-red-500/60 hover:text-red-300"
                >
                  <HugeiconsIcon icon={Cancel01Icon} size={9} strokeWidth={2} />
                </button>
              )}
            </div>
          ))}
        </div>
      )}

      <p className="text-[10.5px] text-[#71717a]">
        Click a swatch to apply it to the selected layer.
      </p>
    </PanelContent>
  );
}

export function DataInputsPanel({
  state,
  onUpdateScene,
}: {
  state: StudioState | null;
  onUpdateScene?: (patch: Record<string, unknown>) => void;
}) {
  const [newInputKey, setNewInputKey] = useState("");
  const [newInputLabel, setNewInputLabel] = useState("");
  const [newInputKind, setNewInputKind] = useState<"text" | "number" | "color" | "boolean">("text");

  return (
    <PanelContent innerClassName="space-y-3 text-xs">
      <p className="text-[11px] leading-relaxed text-[#7e7e88]">
        Parametric scene inputs (<span className="mono text-[#a1a1aa]">scene.inputs</span>) for
        dynamic templates and script bindings.
      </p>
      <div className="space-y-1.5">
        {(state?.scene.inputs ?? []).length === 0 ? (
          <PanelEmptyState>No input variables yet. Add one below.</PanelEmptyState>
        ) : (
          (state?.scene.inputs ?? []).map((inp) => {
            const ktype = typeof inp.kind === "object" && inp.kind ? inp.kind.type : "text";
            return (
              <div
                key={inp.key}
                className="space-y-1.5 rounded-[6px] border border-[#1f1f25] bg-[#151519] p-2"
              >
                <div className="flex items-center justify-between gap-1">
                  <div className="min-w-0">
                    <div className="truncate text-[11px] font-medium text-[#f4f4f5]">
                      {inp.label}
                    </div>
                    <div className="mono text-[9.5px] text-[#71717a]">
                      {inp.key} · {ktype}
                    </div>
                  </div>
                  <Tooltip label="Remove variable">
                    <IconButton
                      size="sm"
                      onClick={() => onUpdateScene?.({ remove_input_key: inp.key })}
                      className="h-5 w-5 text-[#71717a] data-[hovered]:text-[#f4f4f5]"
                    >
                      <HugeiconsIcon icon={Cancel01Icon} size={11} strokeWidth={1.8} />
                    </IconButton>
                  </Tooltip>
                </div>
                {ktype === "color" ? (
                  <ColorPickerRow
                    label="Color"
                    value={String(inp.default_value ?? "#f4f4f5")}
                    onChange={(hex) =>
                      onUpdateScene?.({
                        upsert_input: {
                          key: inp.key,
                          label: inp.label,
                          kind: "color",
                          default_value: hex,
                        },
                      })
                    }
                  />
                ) : ktype === "boolean" ? (
                  <RonaCheckbox
                    label="Enabled"
                    checked={Boolean(inp.default_value)}
                    onCheckedChange={(checked) =>
                      onUpdateScene?.({
                        upsert_input: {
                          key: inp.key,
                          label: inp.label,
                          kind: "boolean",
                          default_value: checked,
                        },
                      })
                    }
                  />
                ) : ktype === "number" ? (
                  <Input
                    type="number"
                    value={String(Number(inp.default_value ?? 0))}
                    onChange={(e) =>
                      onUpdateScene?.({
                        upsert_input: {
                          key: inp.key,
                          label: inp.label,
                          kind: "number",
                          default_value: Number(e.target.value),
                        },
                      })
                    }
                    className="mono h-7"
                  />
                ) : (
                  <Input
                    type="text"
                    value={String(inp.default_value ?? "")}
                    onChange={(e) =>
                      onUpdateScene?.({
                        upsert_input: {
                          key: inp.key,
                          label: inp.label,
                          kind: "text",
                          default_value: e.target.value,
                        },
                      })
                    }
                    className="h-7"
                  />
                )}
              </div>
            );
          })
        )}
      </div>

      <div className="space-y-1.5 rounded-[6px] border border-[#1f1f25] bg-[#151519] p-2.5">
        <div className="text-[11px] font-medium text-[#e4e4e7]">Add Variable</div>
        <Input
          type="text"
          placeholder="Key (e.g. title_text)"
          value={newInputKey}
          onChange={(e) => setNewInputKey(e.target.value)}
          className="mono h-7 text-[11px]"
        />
        <Input
          type="text"
          placeholder="Display label"
          value={newInputLabel}
          onChange={(e) => setNewInputLabel(e.target.value)}
          className="h-7 text-[11px]"
        />
        <div className="flex gap-1.5">
          <div className="flex-1">
            <RonaSelect
              value={newInputKind}
              onChange={(v) => setNewInputKind(v as "text" | "number" | "color" | "boolean")}
              options={[
                { value: "text", label: "Text" },
                { value: "number", label: "Number" },
                { value: "color", label: "Color" },
                { value: "boolean", label: "Boolean" },
              ]}
            />
          </div>
          <Button
            size="sm"
            variant="primary"
            className="h-6 px-2.5 text-[11px]"
            onClick={() => {
              const key = newInputKey.trim().replace(/\s+/g, "_");
              if (!key) return;
              onUpdateScene?.({
                upsert_input: {
                  key,
                  label: newInputLabel.trim() || key,
                  kind: newInputKind,
                },
              });
              setNewInputKey("");
              setNewInputLabel("");
            }}
          >
            Add
          </Button>
        </div>
      </div>
    </PanelContent>
  );
}

type ScriptDrawerTab = "none" | "snippets" | "docs";

export function ScriptPanel({
  mode,
  state,
  onUpdateScene,
  onStateSync,
}: {
  mode?: "forma" | "reel";
  state: StudioState | null;
  onUpdateScene?: (patch: Record<string, unknown>) => void;
  onStateSync?: (next: StudioState, statusText?: string) => void;
}) {
  const visibleSnippets = useMemo(
    () =>
      mode === "forma" ? SCRIPT_SNIPPETS.filter((s) => !s.reelOnly) : SCRIPT_SNIPPETS,
    [mode]
  );
  const savedScript = state?.scene.root_script ?? "";
  const [scriptDraft, setScriptDraft] = useState(savedScript);
  const [drawerTab, setDrawerTab] = useState<ScriptDrawerTab>("none");
  const [wordWrap, setWordWrap] = useState(true);
  const [catalog, setCatalog] = useState<ScriptCatalog | null>(null);
  const [running, setRunning] = useState(false);
  const [runResult, setRunResult] = useState<ScriptRunResult | null>(null);
  const [consoleOpen, setConsoleOpen] = useState(true);
  const [consoleHeight, setConsoleHeight] = useState(148);
  const dragStartRef = useRef<{ y: number; h: number } | null>(null);

  useEffect(() => {
    setScriptDraft(savedScript);
  }, [savedScript, state?.scene.name]);

  useEffect(() => {
    if (drawerTab !== "docs" || catalog) return;
    let alive = true;
    void ronaBridge.getScriptCatalog().then((cat) => {
      if (alive) setCatalog(cat);
    });
    return () => {
      alive = false;
    };
  }, [drawerTab, catalog]);

  const isDirty = scriptDraft !== savedScript;

  const handleRun = useCallback(
    async (sourceOverride?: string) => {
      const src = sourceOverride ?? scriptDraft;
      setRunning(true);
      setConsoleOpen(true);
      try {
        const res = await ronaBridge.runScript(src, state?.clock.time);
        setRunResult(res);
      } catch (err) {
        setRunResult({
          ok: false,
          error: err instanceof Error ? err.message : String(err),
          logs: [],
          overrides: {},
          mutations_applied: 0,
        });
      } finally {
        setRunning(false);
      }
    },
    [scriptDraft, state?.clock.time]
  );

  const handleBakeOnce = useCallback(
    async (sourceOverride?: string) => {
      const src = sourceOverride ?? scriptDraft;
      setRunning(true);
      setConsoleOpen(true);
      try {
        const res = await ronaBridge.bakeScript(src, state?.clock.time ?? 0);
        setRunResult(res);
        if (res.ok && res.mutations_applied > 0) {
          const fresh = await ronaBridge.getState();
          onStateSync?.(fresh, `Baked script (${res.mutations_applied} mutation${res.mutations_applied === 1 ? "" : "s"})`);
        }
      } catch (err) {
        setRunResult({
          ok: false,
          error: err instanceof Error ? err.message : String(err),
          logs: [],
          overrides: {},
          mutations_applied: 0,
        });
      } finally {
        setRunning(false);
      }
    },
    [scriptDraft, state?.clock.time, onStateSync]
  );

  const handleApplyAndRun = useCallback(
    (sourceOverride?: string) => {
      const src = sourceOverride ?? scriptDraft;
      onUpdateScene?.({ root_script: src });
      void handleRun(src);
    },
    [scriptDraft, onUpdateScene, handleRun]
  );

  const handleInsertSnippet = useCallback((code: string) => {
    setScriptDraft((prev) => (prev.trim() ? `${prev.trimEnd()}\n\n${code}\n` : `${code}\n`));
  }, []);

  const startConsoleResize = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    dragStartRef.current = { y: e.clientY, h: consoleHeight };
  };

  const moveConsoleResize = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragStartRef.current) return;
    const dy = dragStartRef.current.y - e.clientY;
    const next = Math.max(84, Math.min(340, dragStartRef.current.h + dy));
    setConsoleHeight(next);
  };

  const endConsoleResize = (e: React.PointerEvent<HTMLDivElement>) => {
    if (dragStartRef.current) {
      try {
        e.currentTarget.releasePointerCapture(e.pointerId);
      } catch {
        // ignore if already released
      }
      dragStartRef.current = null;
    }
  };

  const overrideEntries = Object.entries(runResult?.overrides ?? {});
  const logCount = (runResult?.logs.length ?? 0) + (runResult?.error ? 1 : 0);

  return (
    <div className="flex h-full min-h-0 flex-col bg-[#111114] text-xs">
      {/* Top Script Toolbar */}
      <div className="flex shrink-0 items-center justify-between gap-1.5 border-b border-[#1f1f25] bg-[#131317] px-2.5 py-1.5">
        <div className="flex items-center gap-1">
          <Tooltip label="Snippets">
            <IconButton
              size="sm"
              active={drawerTab === "snippets"}
              onClick={() => setDrawerTab((t) => (t === "snippets" ? "none" : "snippets"))}
            >
              <HugeiconsIcon icon={SparklesIcon} size={13} strokeWidth={1.8} />
            </IconButton>
          </Tooltip>
          <Tooltip label="API Reference">
            <IconButton
              size="sm"
              active={drawerTab === "docs"}
              onClick={() => setDrawerTab((t) => (t === "docs" ? "none" : "docs"))}
            >
              <HugeiconsIcon icon={InfoIcon} size={13} strokeWidth={1.8} />
            </IconButton>
          </Tooltip>
          <Tooltip label="Format code">
            <IconButton
              size="sm"
              disabled={scriptDraft.trim().length === 0}
              onClick={() => {
                const formatted = formatJavaScript(scriptDraft);
                setScriptDraft(formatted);
                onUpdateScene?.({ root_script: formatted });
              }}
            >
              <HugeiconsIcon icon={TextAlignLeftIcon} size={13} strokeWidth={1.8} />
            </IconButton>
          </Tooltip>
          <Tooltip label={wordWrap ? "Word wrap: On" : "Word wrap: Off"}>
            <IconButton
              size="sm"
              active={wordWrap}
              onClick={() => setWordWrap((w) => !w)}
            >
              <HugeiconsIcon icon={TextWrapIcon} size={13} strokeWidth={1.8} />
            </IconButton>
          </Tooltip>
          {scriptDraft.trim().length > 0 && (
            <Tooltip label="Clear script">
              <IconButton
                size="sm"
                onClick={() => {
                  setScriptDraft("");
                  onUpdateScene?.({ root_script: "" });
                  setRunResult(null);
                }}
              >
                <HugeiconsIcon icon={Delete02Icon} size={13} strokeWidth={1.8} />
              </IconButton>
            </Tooltip>
          )}
          {isDirty && (
            <span
              className="ml-0.5 h-1.5 w-1.5 rounded-full bg-amber-400"
              title="Unsaved changes"
            />
          )}
        </div>

        <div className="flex items-center gap-1.5">
          <Tooltip label="Run script" shortcut="Ctrl+Enter">
            <Button
              size="sm"
              variant="default"
              disabled={running}
              className="h-6 gap-1 px-2 text-[10.5px]"
              onClick={() => void handleRun()}
            >
              <HugeiconsIcon icon={PlayIcon} size={11} strokeWidth={2} />
              {running ? "Running…" : "Run"}
            </Button>
          </Tooltip>
          <Tooltip label="Bake once into scene (undoable, gizmos stay free)">
            <Button
              size="sm"
              variant="default"
              disabled={running}
              className="h-6 px-2 text-[10.5px]"
              onClick={() => void handleBakeOnce()}
            >
              Bake
            </Button>
          </Tooltip>
          <Tooltip label="Save as Live per-frame script for playback & render">
            <Button
              size="sm"
              variant="primary"
              className="h-6 px-2 text-[10.5px]"
              onClick={() => handleApplyAndRun()}
            >
              Live
            </Button>
          </Tooltip>
        </div>
      </div>

      {/* Optional Collapsible Snippets Drawer */}
      {drawerTab === "snippets" && (
        <div className="shrink-0 space-y-1.5 border-b border-[#1f1f25] bg-[#141418] p-2.5">
          <div className="flex items-center justify-between">
            <span className="text-[10.5px] font-medium text-[#d4d4d8]">Quick Snippets</span>
            <SubtleButton onClick={() => setDrawerTab("none")}>Close</SubtleButton>
          </div>
          <div className="grid grid-cols-2 gap-1">
            {visibleSnippets.map((sn) => (
              <Tooltip key={sn.label} label={sn.desc}>
                <Button
                  size="sm"
                  variant="subtle"
                  onClick={() => handleInsertSnippet(sn.code)}
                  className="h-6 w-full justify-start px-2 text-[10.5px] font-normal text-[#d4d4d8]"
                >
                  + {sn.label}
                </Button>
              </Tooltip>
            ))}
          </div>
        </div>
      )}

      {/* Optional Collapsible API Reference Drawer */}
      {drawerTab === "docs" && (
        <div className="max-h-[210px] shrink-0 space-y-2 overflow-y-auto border-b border-[#1f1f25] bg-[#141418] p-2.5">
          <div className="flex items-center justify-between">
            <span className="text-[10.5px] font-medium text-[#d4d4d8]">
              Script API
            </span>
            <SubtleButton onClick={() => setDrawerTab("none")}>Close</SubtleButton>
          </div>

          <div className="space-y-1.5 text-[10.5px]">
            <div>
              <div className="mb-1 text-[10px] font-medium text-[#8a8a93]">Globals</div>
              <div className="space-y-1">
                {(catalog?.globals ?? []).map((g) => (
                  <div
                    key={g.name}
                    className="rounded-[4px] border border-[#1f1f25] bg-[#111114] px-2 py-1"
                  >
                    <div className="mono text-[10.5px] text-[#f4f4f5]">
                      {g.name}
                      {g.detail ? (
                        <span className="text-[#7e7e88]"> — {g.detail}</span>
                      ) : null}
                    </div>
                    {g.doc ? <div className="text-[10px] text-[#8a8a93]">{g.doc}</div> : null}
                  </div>
                ))}
              </div>
            </div>

            {(catalog?.scene_members ?? []).length > 0 && (
              <div>
                <div className="mb-1 text-[10px] font-medium text-[#8a8a93]">scene.*</div>
                <div className="flex flex-wrap gap-1">
                  {catalog!.scene_members.map((m) => (
                    <Tooltip key={m.name} label={m.doc || m.detail || m.name}>
                      <span className="mono rounded-[4px] border border-[#23232a] bg-[#111114] px-1.5 py-0.5 text-[10px] text-[#d4d4d8]">
                        {m.name}
                      </span>
                    </Tooltip>
                  ))}
                </div>
              </div>
            )}

            {(catalog?.node_members ?? []).length > 0 && (
              <div>
                <div className="mb-1 text-[10px] font-medium text-[#8a8a93]">node.*</div>
                <div className="flex flex-wrap gap-1">
                  {catalog!.node_members.map((m) => (
                    <Tooltip key={m.name} label={m.doc || m.detail || m.name}>
                      <span className="mono rounded-[4px] border border-[#23232a] bg-[#111114] px-1.5 py-0.5 text-[10px] text-[#d4d4d8]">
                        {m.name}
                      </span>
                    </Tooltip>
                  ))}
                </div>
              </div>
            )}

            {(catalog?.ease_members ?? []).length > 0 && (
              <div>
                <div className="mb-1 text-[10px] font-medium text-[#8a8a93]">ease.*</div>
                <div className="flex flex-wrap gap-1">
                  {catalog!.ease_members.map((m) => (
                    <span
                      key={m.name}
                      className="mono rounded-[4px] border border-[#23232a] bg-[#111114] px-1.5 py-0.5 text-[10px] text-[#a1a1aa]"
                    >
                      {m.name}
                    </span>
                  ))}
                </div>
              </div>
            )}
          </div>
        </div>
      )}

      {/* Main Code Editor Area (full-bleed height) */}
      <div className="min-h-0 flex-1 overflow-hidden">
        <CodeScriptEditor
          value={scriptDraft}
          onChange={setScriptDraft}
          onCommit={(next) => {
            setScriptDraft(next);
            onUpdateScene?.({ root_script: next });
          }}
          onRun={(current) => {
            setScriptDraft(current);
            handleApplyAndRun(current);
          }}
          layers={state?.layers ?? []}
          fullHeight
          wordWrap={wordWrap}
          className="h-full"
          placeholder={
            '// Write JavaScript for this scene\n// t, duration, fps, scene, inputs, ease\n// Ctrl+Enter to run'
          }
        />
      </div>

      {/* Connected Console Output Drawer with Drag Resize Handle */}
      <div className="flex shrink-0 flex-col border-t border-[#1f1f25] bg-[#0e0e11]">
        {consoleOpen && (
          <div
            onPointerDown={startConsoleResize}
            onPointerMove={moveConsoleResize}
            onPointerUp={endConsoleResize}
            className="flex h-1.5 cursor-ns-resize items-center justify-center bg-[#131317] hover:bg-[#23232a]"
            title="Drag to resize console"
          >
            <span className="h-[2px] w-8 rounded-full bg-[#32323b]" />
          </div>
        )}

        <div className="flex items-center justify-between gap-1.5 border-b border-[#1c1c22] bg-[#131317] px-2.5 py-1">
          <Button
            variant="ghost"
            size="sm"
            onClick={() => setConsoleOpen((o) => !o)}
            className="h-5 gap-1 px-1 text-[10.5px] text-[#d4d4d8]"
          >
            <HugeiconsIcon
              icon={consoleOpen ? ArrowDown01Icon : ArrowRight01Icon}
              size={11}
              strokeWidth={1.8}
            />
            <span>Console</span>
            {logCount > 0 && (
              <span className="mono rounded bg-[#23232a] px-1 text-[9.5px] text-[#a1a1aa]">
                {logCount}
              </span>
            )}
          </Button>

          <div className="flex items-center gap-1.5">
            {runResult && (
              <span
                className={`mono text-[10px] ${
                  runResult.ok ? "text-[#a1a1aa]" : "text-red-400"
                }`}
              >
                {runResult.ok
                  ? `OK · ${runResult.mutations_applied} mutation${
                      runResult.mutations_applied === 1 ? "" : "s"
                    }`
                  : "Error"}
              </span>
            )}
            {runResult && (
              <Tooltip label="Clear console">
                <IconButton
                  size="sm"
                  onClick={() => setRunResult(null)}
                  className="h-5 w-5 text-[#71717a] data-[hovered]:text-[#f4f4f5]"
                >
                  <HugeiconsIcon icon={Delete02Icon} size={11} strokeWidth={1.8} />
                </IconButton>
              </Tooltip>
            )}
          </div>
        </div>

        {consoleOpen && (
          <div
            style={{ height: consoleHeight }}
            className="mono select-text cursor-text overflow-y-auto p-2 text-[10.5px] leading-relaxed"
          >
            {!runResult ? (
              <div className="text-[#71717a]">
                Press Run or Ctrl+Enter to evaluate at t ={" "}
                {(state?.clock.time ?? 0).toFixed(2)}s.
              </div>
            ) : (
              <div className="space-y-1.5">
                {runResult.error && (
                  <div className="rounded-[4px] border border-red-500/30 bg-red-950/35 px-2 py-1.5 whitespace-pre-wrap text-red-300">
                    {runResult.error}
                  </div>
                )}

                {runResult.logs.map((line, idx) => (
                  <ConsoleLogRow key={`${idx}-${line}`} line={line} index={idx} />
                ))}

                {overrideEntries.length > 0 && (
                  <div className="space-y-0.5 pt-1">
                    <div className="text-[9.5px] uppercase tracking-wider text-[#71717a]">
                      Overrides ({overrideEntries.length})
                    </div>
                    {overrideEntries.map(([k, v]) => (
                      <div key={k} className="text-[#a1a1aa]">
                        <span className="text-[#e4e4e7]">{k}</span> ={" "}
                        <span>{JSON.stringify(v)}</span>
                      </div>
                    ))}
                  </div>
                )}

                {runResult.ok && runResult.logs.length === 0 && overrideEntries.length === 0 && (
                  <div className="text-[#71717a]">
                    Evaluated cleanly ({runResult.mutations_applied} mutation
                    {runResult.mutations_applied === 1 ? "" : "s"}). Use{" "}
                    <span className="text-[#a1a1aa]">console.log(...)</span> to print output.
                  </div>
                )}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

export function ProjectsPanel({
  mode,
  state,
  onUpdateScene,
  onResetDemo,
  onOpenProjectDialog,
  onSaveProject,
  onOpenRecentProject,
}: {
  mode: "forma" | "reel";
  state: StudioState | null;
  onUpdateScene?: (patch: Record<string, unknown>) => void;
  onResetDemo?: () => void;
  onOpenProjectDialog?: () => void;
  onSaveProject?: () => void;
  onOpenRecentProject?: (path: string) => void;
}) {
  return (
    <PanelContent innerClassName="space-y-3 text-xs">
      <div className="grid grid-cols-3 gap-1">
        <Button
          size="sm"
          variant="default"
          className="h-7 px-1.5 text-[10.5px]"
          onClick={() => onResetDemo?.()}
        >
          New
        </Button>
        <Button
          size="sm"
          variant="default"
          className="h-7 px-1.5 text-[10.5px]"
          onClick={() => onOpenProjectDialog?.()}
        >
          Open
        </Button>
        <Button
          size="sm"
          variant="primary"
          className="h-7 px-1.5 text-[10.5px]"
          onClick={() => onSaveProject?.()}
        >
          Save
        </Button>
      </div>

      {state && (
        <div className="space-y-2 rounded-[6px] border border-[#1f1f25] bg-[#151519] p-2.5">
          <div className="text-[11px] font-medium text-[#e4e4e7]">Canvas Settings</div>
          <Input
            type="text"
            value={state.scene.name}
            onChange={(e) => onUpdateScene?.({ name: e.target.value })}
            className="h-7"
          />
          <div className="grid grid-cols-2 gap-1">
            {CANVAS_PRESETS.map((pr) => {
              const active = state.scene.width === pr.w && state.scene.height === pr.h;
              const label = mode === "forma" && "formaLabel" in pr ? pr.formaLabel : pr.label;
              return (
                <PillToggle
                  key={pr.label}
                  active={active}
                  onClick={() => onUpdateScene?.({ width: pr.w, height: pr.h })}
                  className="h-6 text-[10px]"
                >
                  {label}
                </PillToggle>
              );
            })}
          </div>
          {mode === "reel" && (
            <div className="grid grid-cols-2 gap-1.5">
              <label className="space-y-0.5">
                <span className="text-[10px] text-[#7e7e88]">FPS</span>
                <Input
                  type="number"
                  min={1}
                  max={120}
                  value={String(state.scene.fps)}
                  onChange={(e) => onUpdateScene?.({ fps: Number(e.target.value) })}
                  className="mono h-7"
                />
              </label>
              <label className="space-y-0.5">
                <span className="text-[10px] text-[#7e7e88]">Duration (s)</span>
                <Input
                  type="number"
                  min={0.5}
                  step={0.5}
                  value={String(Number(state.scene.duration.toFixed(1)))}
                  onChange={(e) => onUpdateScene?.({ duration: Number(e.target.value) })}
                  className="mono h-7"
                />
              </label>
            </div>
          )}
          <ColorPickerRow
            label="Background"
            value={state.scene.bg_hex ?? "#0E131F"}
            onChange={(hex) => onUpdateScene?.({ bg_hex: hex })}
            className="pt-1"
          />
        </div>
      )}

      <div className="space-y-1.5">
        <div className="text-[11px] font-medium text-[#d4d4d8]">Recent Projects</div>
        {(state?.recent_projects ?? []).length === 0 ? (
          <PanelEmptyState>No recent projects yet.</PanelEmptyState>
        ) : (
          (state?.recent_projects ?? []).map((rp) => (
            <Button
              key={rp.path}
              variant="default"
              onClick={() => onOpenRecentProject?.(rp.path)}
              className="h-auto w-full flex-col items-start gap-0.5 rounded-[6px] border-[#1f1f25] bg-[#151519] p-2 text-left font-normal data-[hovered]:border-[#32323b] data-[hovered]:bg-[#1a1a20]"
            >
              <span className="w-full truncate text-[11px] font-medium text-[#f4f4f5]">
                {rp.name}
              </span>
              <span className="mono w-full truncate text-[9.5px] text-[#71717a]">
                {rp.width}×{rp.height} · {rp.path}
              </span>
            </Button>
          ))
        )}
      </div>
    </PanelContent>
  );
}
