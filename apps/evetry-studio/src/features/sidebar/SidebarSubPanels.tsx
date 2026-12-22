import { useEffect, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import { Cancel01Icon } from "@hugeicons/core-free-icons";
import { Button } from "@/components/ui/button";
import { RonaCheckbox } from "@/components/ui/checkbox";
import { ColorPickerRow } from "@/components/ui/color-picker";
import { Input } from "@/components/ui/input";
import { PanelContent, PanelEmptyState } from "@/components/ui/panel";
import { RonaSelect } from "@/components/ui/select";
import type { StudioState } from "@/lib/rona-types";

const CANVAS_PRESETS = [
  { label: "16:9 HD", w: 1920, h: 1080 },
  { label: "9:16 Reels", w: 1080, h: 1920 },
  { label: "1:1 Square", w: 1080, h: 1080 },
  { label: "4:5 Feed", w: 1080, h: 1350 },
];

const SCRIPT_SNIPPETS = [
  {
    label: "Rotasi Halus",
    code: "// Putar semua child perlahan\n// node.transform.rotation = t * 30;\n",
  },
  {
    label: "Denyut Skala",
    code: "// Efek pulse berdasarkan waktu t\n// const s = 1 + Math.sin(t * 4) * 0.08;\n",
  },
];

export function TextPresetsPanel({
  mode,
  onAddNode,
}: {
  mode: "forma" | "reel";
  onAddNode: (kind: string, name?: string | null) => void;
}) {
  return (
    <PanelContent innerClassName="space-y-2">
      <p className="text-[11px] text-[#7e7e88]">
        Klik preset untuk menambahkan layer teks langsung ke kanvas.
      </p>
      <button
        type="button"
        onClick={() => onAddNode("text", "Headline")}
        className="flex w-full cursor-pointer flex-col items-start rounded-[6px] border border-[#1f1f25] bg-[#151519] px-3 py-2.5 text-left transition-colors hover:border-[#32323b] hover:bg-[#1a1a20]"
      >
        <span className="text-[15px] font-semibold tracking-tight text-[#f4f4f5]">Judul Utama</span>
        <span className="text-[10px] text-[#71717a]">Headline · Bold</span>
      </button>
      <button
        type="button"
        onClick={() => onAddNode("text", "Subheading")}
        className="flex w-full cursor-pointer flex-col items-start rounded-[6px] border border-[#1f1f25] bg-[#151519] px-3 py-2 text-left transition-colors hover:border-[#32323b] hover:bg-[#1a1a20]"
      >
        <span className="text-[13px] font-medium text-[#e4e4e7]">Subjudul</span>
        <span className="text-[10px] text-[#71717a]">Subheading · Medium</span>
      </button>
      <button
        type="button"
        onClick={() => onAddNode("text", mode === "reel" ? "Caption" : "Body Text")}
        className="flex w-full cursor-pointer flex-col items-start rounded-[6px] border border-[#1f1f25] bg-[#151519] px-3 py-2 text-left transition-colors hover:border-[#32323b] hover:bg-[#1a1a20]"
      >
        <span className="text-xs text-[#d4d4d8]">
          {mode === "reel" ? "Teks Caption / Subtitle" : "Teks Paragraf"}
        </span>
        <span className="text-[10px] text-[#71717a]">
          {mode === "reel" ? "Lower Third · Regular" : "Body · Regular"}
        </span>
      </button>
    </PanelContent>
  );
}

export function TemplatesPanel({
  state,
  onApplyTemplate,
}: {
  state: StudioState | null;
  onApplyTemplate: (templateId: string) => void;
}) {
  const templates = state?.templates ?? [];
  return (
    <PanelContent innerClassName="space-y-1.5">
      {templates.map((tpl) => (
        <button
          key={tpl.id}
          type="button"
          onClick={() => onApplyTemplate(tpl.id)}
          className="w-full cursor-pointer rounded-[6px] border border-[#1f1f25] bg-[#151519] p-2.5 text-left transition-colors hover:border-[#32323b] hover:bg-[#1a1a20]"
        >
          <div className="text-xs font-medium text-[#f4f4f5]">{tpl.name}</div>
          <div className="mono mt-0.5 text-[10px] text-[#7e7e88]">
            {tpl.category} · {tpl.width}×{tpl.height} · {tpl.duration}s
          </div>
        </button>
      ))}
    </PanelContent>
  );
}

export function BrandKitPanel({
  state,
  onApplyBrandColor,
}: {
  state: StudioState | null;
  onApplyBrandColor: (hex: string) => void;
}) {
  const brand = state?.brand_kit;
  return (
    <PanelContent innerClassName="space-y-3">
      <div className="text-xs font-medium text-[#f4f4f5]">{brand?.brand_name ?? "Rona Brand"}</div>
      <div className="grid grid-cols-3 gap-2">
        {(brand?.colors ?? []).map((hex) => (
          <button
            key={hex}
            type="button"
            onClick={() => onApplyBrandColor(hex)}
            title={`Terapkan ${hex} ke layer terpilih`}
            className="flex cursor-pointer flex-col items-center gap-1 rounded-[6px] border border-[#1f1f25] bg-[#151519] p-1.5 transition-colors hover:border-[#32323b]"
          >
            <span className="h-7 w-full rounded-[4px]" style={{ background: hex }} />
            <span className="mono text-[9px] text-[#7e7e88]">{hex}</span>
          </button>
        ))}
      </div>
      <p className="text-[10.5px] text-[#71717a]">
        Klik swatch warna untuk langsung mewarnai layer yang sedang dipilih.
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
        Variabel input parametrik scene (`scene.inputs`) untuk template dinamis dan binding data.
      </p>
      <div className="space-y-1.5">
        {(state?.scene.inputs ?? []).length === 0 ? (
          <PanelEmptyState>Belum ada variabel input. Tambahkan di bawah.</PanelEmptyState>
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
                    <div className="truncate text-[11px] font-medium text-[#f4f4f5]">{inp.label}</div>
                    <div className="mono text-[9.5px] text-[#71717a]">
                      {inp.key} · {ktype}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() => onUpdateScene?.({ remove_input_key: inp.key })}
                    className="cursor-pointer rounded p-1 text-[#71717a] hover:bg-[#23232a] hover:text-[#f4f4f5]"
                    title="Hapus variabel"
                  >
                    <HugeiconsIcon icon={Cancel01Icon} size={11} strokeWidth={1.8} />
                  </button>
                </div>
                {ktype === "color" ? (
                  <ColorPickerRow
                    label="Warna"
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
                    label="Aktif"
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
        <div className="text-[11px] font-medium text-[#e4e4e7]">Tambah Variabel</div>
        <Input
          type="text"
          placeholder="key (mis: title_text)"
          value={newInputKey}
          onChange={(e) => setNewInputKey(e.target.value)}
          className="mono h-7 text-[11px]"
        />
        <Input
          type="text"
          placeholder="Label tampilan"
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
                { value: "text", label: "Teks" },
                { value: "number", label: "Angka" },
                { value: "color", label: "Warna" },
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
            Tambah
          </Button>
        </div>
      </div>
    </PanelContent>
  );
}

export function ScriptPanel({
  state,
  onUpdateScene,
}: {
  state: StudioState | null;
  onUpdateScene?: (patch: Record<string, unknown>) => void;
}) {
  const [scriptDraft, setScriptDraft] = useState(state?.scene.root_script ?? "");

  useEffect(() => {
    setScriptDraft(state?.scene.root_script ?? "");
  }, [state?.scene.root_script, state?.scene.name]);

  return (
    <PanelContent innerClassName="space-y-3 text-xs">
      <div className="flex items-center justify-between">
        <span className="text-[11px] font-medium text-[#e4e4e7]">Scene Script (Boa JS)</span>
        <Button
          size="sm"
          variant="primary"
          className="h-6 px-2 text-[10.5px]"
          onClick={() => onUpdateScene?.({ root_script: scriptDraft })}
        >
          Terapkan
        </Button>
      </div>
      <textarea
        rows={10}
        value={scriptDraft}
        onChange={(e) => setScriptDraft(e.target.value)}
        placeholder={
          "// Script level scene (dievaluasi setiap frame)\n// Variabel tersedia: t, duration, fps, width, height"
        }
        className="mono w-full resize-y rounded-[6px] border border-[#23232a] bg-[#141418] p-2 text-[11px] text-[#f4f4f5] focus:border-white/40 focus:outline-none"
      />
      <div className="space-y-1">
        <span className="text-[10px] text-[#7e7e88]">Sisipkan Snippet Cepat</span>
        <div className="grid grid-cols-2 gap-1">
          {SCRIPT_SNIPPETS.map((sn) => (
            <button
              key={sn.label}
              type="button"
              onClick={() => setScriptDraft((prev) => (prev ? `${prev}\n${sn.code}` : sn.code))}
              className="cursor-pointer rounded-[5px] border border-[#23232a] bg-[#151519] px-2 py-1 text-[10px] text-[#a1a1aa] transition-colors hover:border-[#32323b] hover:text-[#f4f4f5]"
            >
              + {sn.label}
            </button>
          ))}
        </div>
      </div>
      <p className="text-[10px] leading-relaxed text-[#71717a]">
        Script per-node dapat diedit melalui panel kanan → tab{" "}
        <span className="text-[#d4d4d8]">Properti</span>.
      </p>
    </PanelContent>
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
        <Button size="sm" variant="default" className="h-7 px-1.5 text-[10.5px]" onClick={() => onResetDemo?.()}>
          Baru
        </Button>
        <Button size="sm" variant="default" className="h-7 px-1.5 text-[10.5px]" onClick={() => onOpenProjectDialog?.()}>
          Buka
        </Button>
        <Button size="sm" variant="primary" className="h-7 px-1.5 text-[10.5px]" onClick={() => onSaveProject?.()}>
          Simpan
        </Button>
      </div>

      {state && (
        <div className="space-y-2 rounded-[6px] border border-[#1f1f25] bg-[#151519] p-2.5">
          <div className="text-[11px] font-medium text-[#e4e4e7]">Pengaturan Kanvas</div>
          <Input
            type="text"
            value={state.scene.name}
            onChange={(e) => onUpdateScene?.({ name: e.target.value })}
            className="h-7"
          />
          <div className="grid grid-cols-2 gap-1">
            {CANVAS_PRESETS.map((pr) => {
              const active = state.scene.width === pr.w && state.scene.height === pr.h;
              return (
                <button
                  key={pr.label}
                  type="button"
                  onClick={() => onUpdateScene?.({ width: pr.w, height: pr.h })}
                  className={`cursor-pointer rounded-[5px] border px-1.5 py-1 text-[10px] transition-colors ${
                    active
                      ? "border-white/25 bg-[#f4f4f5] font-medium text-[#09090b]"
                      : "border-[#23232a] bg-[#141418] text-[#8a8a93] hover:border-[#32323b] hover:text-[#e4e4e7]"
                  }`}
                >
                  {pr.label}
                </button>
              );
            })}
          </div>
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
            {mode === "reel" && (
              <label className="space-y-0.5">
                <span className="text-[10px] text-[#7e7e88]">Durasi (dtk)</span>
                <Input
                  type="number"
                  min={0.5}
                  step={0.5}
                  value={String(Number(state.scene.duration.toFixed(1)))}
                  onChange={(e) => onUpdateScene?.({ duration: Number(e.target.value) })}
                  className="mono h-7"
                />
              </label>
            )}
          </div>
          <ColorPickerRow
            label="Latar Kanvas"
            value={state.scene.bg_hex ?? "#0E131F"}
            onChange={(hex) => onUpdateScene?.({ bg_hex: hex })}
            className="pt-1"
          />
        </div>
      )}

      <div className="space-y-1.5">
        <div className="text-[11px] font-medium text-[#d4d4d8]">Proyek Terakhir</div>
        {(state?.recent_projects ?? []).length === 0 ? (
          <PanelEmptyState>Belum ada riwayat proyek tersimpan.</PanelEmptyState>
        ) : (
          (state?.recent_projects ?? []).map((rp) => (
            <button
              key={rp.path}
              type="button"
              onClick={() => onOpenRecentProject?.(rp.path)}
              className="w-full cursor-pointer rounded-[6px] border border-[#1f1f25] bg-[#151519] p-2 text-left transition-colors hover:border-[#32323b] hover:bg-[#1a1a20]"
            >
              <div className="truncate text-[11px] font-medium text-[#f4f4f5]">{rp.name}</div>
              <div className="mono truncate text-[9.5px] text-[#71717a]">
                {rp.width}×{rp.height} · {rp.path}
              </div>
            </button>
          ))
        )}
      </div>
    </PanelContent>
  );
}
