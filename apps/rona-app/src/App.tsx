import { useCallback, useEffect, useRef, useState } from "react";
import { HugeiconsIcon } from "@hugeicons/react";
import {
  CircleIcon,
  Copy01Icon,
  Delete02Icon,
  Download01Icon,
  Folder01Icon,
  FolderOpenIcon,
  Home01Icon,
  Image01Icon,
  MagnetIcon,
  RedoIcon,
  RefreshIcon,
  Settings01Icon,
  SlidersHorizontalIcon,
  SparklesIcon,
  SquareIcon,
  TextIcon,
  UndoIcon,
  UngroupItemsIcon,
  ZoomInAreaIcon,
  ZoomOutAreaIcon,
} from "@hugeicons/core-free-icons";
import { AssistantPanel } from "@/components/AssistantPanel";
import { ExportDialog, type ExportFormat } from "@/components/ExportDialog";
import { InspectorPanel } from "@/components/InspectorPanel";
import { LauncherView } from "@/components/LauncherView";
import { LayersAndMedia } from "@/components/LayersAndMedia";
import { SceneSettingsDialog } from "@/components/SceneSettingsDialog";
import { SettingsDialog } from "@/components/SettingsDialog";
import { TimelineDock } from "@/components/TimelineDock";
import { Button } from "@/components/ui/button";
import { ViewportStage } from "@/components/ViewportStage";
import { ronaBridge } from "@/lib/rona-bridge";
import {
  findLayerById,
  type AppSettings,
  type StudioState,
  type ViewportInput,
} from "@/lib/rona-types";

const DEFAULT_SETTINGS: AppSettings = {
  default_mode: "forma",
  snap_threshold_px: 9.0,
  angle_magnet_deg: 6.5,
  keymap: {
    additive_select: "shift",
    constrain: "shift",
    from_center: "alt",
    bypass_snap: "ctrl",
    pan_button: "middle",
  },
};

export default function App() {
  const [state, setState] = useState<StudioState | null>(null);
  const [status, setStatus] = useState("Ready");
  const [mode, setMode] = useState<"launcher" | "forma" | "reel">("forma");
  const [sceneOpen, setSceneOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [aiOpen, setAiOpen] = useState(false);
  const [exportFormat, setExportFormat] = useState<ExportFormat | null>(null);
  const [exporting, setExporting] = useState(false);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [activeCompoundId, setActiveCompoundId] = useState<string | null>(null);
  const [curveMode, setCurveMode] = useState(false);

  // Sequence counter global: hanya buang response yang benar-benar lebih lama dari yang sudah diterapkan
  const stateSeqRef = useRef(0);
  const lastAppliedSeqRef = useRef(0);
  const applyState = useCallback((seq: number, next: StudioState) => {
    if (seq >= lastAppliedSeqRef.current) {
      lastAppliedSeqRef.current = seq;
      setState(next);
    }
  }, []);

  const runAction = useCallback(async (label: string, fn: () => Promise<StudioState>) => {
    const seq = ++stateSeqRef.current;
    try {
      const next = await fn();
      applyState(seq, next);
      setStatus(label);
    } catch (err) {
      setStatus(String(err));
    }
  }, [applyState]);

  const handleInput = useCallback(async (input: ViewportInput) => {
    if (!ronaBridge.isAvailable()) return;
    const seq = ++stateSeqRef.current;
    try {
      const res = await ronaBridge.sendInput(input);
      applyState(seq, res.state);
    } catch (err) {
      setStatus(String(err));
    }
  }, [applyState]);

  // Coalescing single-flight untuk updateNode cepat (slider opacity, color picker, efek, volume)
  const nodePatchInFlightRef = useRef(false);
  const nodePatchQueueRef = useRef<Map<string, Record<string, unknown>>>(new Map());
  const nodePatchWaitersRef = useRef<Array<() => void>>([]);

  const flushNodePatches = useCallback(async () => {
    if (nodePatchInFlightRef.current) return;
    nodePatchInFlightRef.current = true;
    try {
      while (nodePatchQueueRef.current.size > 0) {
        const entries = Array.from(nodePatchQueueRef.current.entries());
        nodePatchQueueRef.current.clear();
        for (const [id, patch] of entries) {
          const seq = ++stateSeqRef.current;
          try {
            const next = await ronaBridge.updateNode(id, patch);
            applyState(seq, next);
          } catch (err) {
            setStatus(String(err));
          }
        }
      }
    } finally {
      nodePatchInFlightRef.current = false;
      const waiters = nodePatchWaitersRef.current.splice(0);
      for (const resolve of waiters) resolve();
    }
  }, [applyState]);

  const handleUpdateNode = useCallback(
    (id: string, patch: Record<string, unknown>): Promise<void> => {
      if (!ronaBridge.isAvailable()) return Promise.resolve();
      const prev = nodePatchQueueRef.current.get(id);
      if (prev) {
        const merged: Record<string, unknown> = { ...prev, ...patch };
        if (
          prev.effect_params &&
          patch.effect_params &&
          typeof prev.effect_params === "object" &&
          typeof patch.effect_params === "object"
        ) {
          merged.effect_params = {
            ...(prev.effect_params as Record<string, unknown>),
            ...(patch.effect_params as Record<string, unknown>),
          };
        }
        nodePatchQueueRef.current.set(id, merged);
      } else {
        nodePatchQueueRef.current.set(id, { ...patch });
      }
      return new Promise<void>((resolve) => {
        nodePatchWaitersRef.current.push(resolve);
        void flushNodePatches();
      });
    },
    [flushNodePatches]
  );

  // Pastikan activeCompoundId selalu valid jika grup dihapus atau dibongkar
  useEffect(() => {
    if (!activeCompoundId || !state) return;
    const exists = state.layers.some(
      (l) => l.id === activeCompoundId && l.kind === "group" && (l.child_count > 0 || (l.children?.length ?? 0) > 0)
    );
    if (!exists) setActiveCompoundId(null);
  }, [activeCompoundId, state]);

  useEffect(() => {
    if (!ronaBridge.isAvailable()) {
      setStatus("Preview Mode (Tauri IPC belum terhubung)");
      return;
    }
    void runAction("Ready", () => ronaBridge.getState());
    void ronaBridge.getSettings().then((s) => {
      if (s?.keymap) setSettings(s);
    }).catch(() => {});
    return ronaBridge.onDropFiles(async (paths) => {
      for (const p of paths) {
        await runAction(`Imported: ${p.split(/[\\/]/).pop()}`, () => ronaBridge.importMedia(p));
      }
    });
  }, [runAction]);

  // Clipboard image paste (Ctrl+V)
  useEffect(() => {
    const onPaste = async (ev: ClipboardEvent) => {
      if (!ronaBridge.isAvailable() || !ev.clipboardData) return;
      const items = Array.from(ev.clipboardData.items);
      const img = items.find((i) => i.type.startsWith("image/"));
      if (!img) return;
      const file = img.getAsFile();
      if (!file) return;
      const buf = new Uint8Array(await file.arrayBuffer());
      await runAction("Pasted image", () =>
        ronaBridge.importMediaBytes(file.name || "clipboard.png", Array.from(buf))
      );
    };
    window.addEventListener("paste", onPaste);
    return () => window.removeEventListener("paste", onPaste);
  }, [runAction]);

  // Playback tick + live audio pump loop (single-flight agar tick tidak menumpuk atau menimpa pause/seek)
  useEffect(() => {
    if (!state?.clock.is_playing || !ronaBridge.isAvailable()) return;
    let cancelled = false;
    let tickInFlight = false;
    let lastSent = performance.now();
    let raf = 0;
    const step = (now: number) => {
      if (cancelled) return;
      if (!tickInFlight) {
        const dt = Math.min(0.1, Math.max(0.001, (now - lastSent) / 1000));
        lastSent = now;
        tickInFlight = true;
        void handleInput({ type: "tick", dt_secs: dt }).finally(() => {
          tickInFlight = false;
        });
      }
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    const audioTimer = setInterval(() => {
      if (!cancelled) void ronaBridge.pumpAudio().catch(() => {});
    }, 40);
    return () => {
      cancelled = true;
      cancelAnimationFrame(raf);
      clearInterval(audioTimer);
    };
  }, [state?.clock.is_playing, handleInput]);

  // Global keyboard shortcuts
  useEffect(() => {
    const onKey = (ev: KeyboardEvent) => {
      const tag = (ev.target as HTMLElement | null)?.tagName ?? "";
      if (["INPUT", "TEXTAREA", "SELECT"].includes(tag)) return;
      const mod = ev.ctrlKey || ev.metaKey;

      if (mod && ev.key.toLowerCase() === "k") {
        ev.preventDefault();
        setAiOpen((v) => !v);
      } else if (mod && ev.key.toLowerCase() === "b") {
        const sel = state?.selected ?? [];
        if (sel.length === 1) {
          ev.preventDefault();
          void runAction("Split clip", () => ronaBridge.splitNodeAtPlayhead(sel[0]));
        }
      } else if (mod && ev.key.toLowerCase() === "z") {
        ev.preventDefault();
        void runAction(ev.shiftKey ? "Redo" : "Undo", () =>
          ev.shiftKey ? ronaBridge.redo() : ronaBridge.undo()
        );
      } else if (mod && ev.key.toLowerCase() === "y") {
        ev.preventDefault();
        void runAction("Redo", () => ronaBridge.redo());
      } else if (mod && ev.key.toLowerCase() === "s") {
        ev.preventDefault();
        const target = !ev.shiftKey ? state?.project_path ?? null : null;
        void (async () => {
          const path = target ?? (await ronaBridge.pickSaveProject(state?.project_path ?? "project.rona"));
          if (path) await runAction(`Saved: ${path}`, () => ronaBridge.saveProject(path));
        })();
      } else if (mod && ev.key.toLowerCase() === "o") {
        ev.preventDefault();
        void (async () => {
          const path = await ronaBridge.pickOpenProject();
          if (path) {
            await runAction(`Opened: ${path}`, () => ronaBridge.openProject(path));
            setMode("forma");
          }
        })();
      } else if (mod && ev.key.toLowerCase() === "d") {
        ev.preventDefault();
        void runAction("Duplicated", () => ronaBridge.duplicateSelected());
      } else if (mod && ev.key.toLowerCase() === "g") {
        ev.preventDefault();
        if (ev.shiftKey) setActiveCompoundId(null);
        void runAction(ev.shiftKey ? "Ungrouped" : "Grouped", () =>
          ev.shiftKey ? ronaBridge.ungroupSelected() : ronaBridge.groupSelected()
        );
      } else if (ev.code === "Space") {
        ev.preventDefault();
        if (state) void handleInput({ type: "set_playing", playing: !state.clock.is_playing });
      } else if (ev.key === "Delete" || ev.key === "Backspace") {
        void runAction("Deleted", () => ronaBridge.deleteSelected());
      } else if (ev.key === "0") {
        void handleInput({ type: "fit_scene", padding_px: 32 });
      } else if (ev.key === "Escape") {
        void handleInput({ type: "cancel_drag" });
        if (aiOpen) {
          setAiOpen(false);
        } else if (activeCompoundId) {
          const parentId = activeCompoundId;
          setActiveCompoundId(null);
          void handleInput({ type: "set_edit_scope", group_id: null });
          void handleInput({ type: "select_nodes", ids: [parentId] });
        } else {
          setCurveMode(false);
          void handleInput({ type: "clear_selection" });
        }
      } else if (["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(ev.key)) {
        const sel = state?.selected ?? [];
        if (sel.length !== 1 || !state) return;
        const layer = findLayerById(state.layers, sel[0]);
        if (!layer) return;
        ev.preventDefault();
        const d = ev.shiftKey ? 10 : 1;
        const patch: Record<string, unknown> = {};
        if (ev.key === "ArrowLeft") patch.x = layer.x - d;
        if (ev.key === "ArrowRight") patch.x = layer.x + d;
        if (ev.key === "ArrowUp") patch.y = layer.y - d;
        if (ev.key === "ArrowDown") patch.y = layer.y + d;
        void runAction("Nudged", () => ronaBridge.updateNode(layer.id, patch));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [state, aiOpen, activeCompoundId, runAction, handleInput]);

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-zinc-950 text-zinc-100">
      <header className="flex h-11 shrink-0 items-center justify-between gap-2 overflow-x-auto border-b border-zinc-800 bg-zinc-950 px-3 no-scrollbar">
        <div className="flex shrink-0 items-center gap-1.5">
          <Button
            size="icon"
            variant={mode === "launcher" ? "active" : "ghost"}
            title="Launcher / Recent Projects"
            onClick={() => setMode("launcher")}
          >
            <HugeiconsIcon icon={Home01Icon} size={14} strokeWidth={1.8} />
          </Button>
          <div className="flex rounded-md border border-zinc-800 bg-zinc-900 p-0.5 text-[11px]">
            <button
              onClick={() => setMode("forma")}
              className={`cursor-pointer rounded px-2.5 py-0.5 font-medium transition-colors ${
                mode === "forma" ? "bg-zinc-700 text-white" : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              Forma
            </button>
            <button
              onClick={() => setMode("reel")}
              className={`cursor-pointer rounded px-2.5 py-0.5 font-medium transition-colors ${
                mode === "reel" ? "bg-zinc-700 text-white" : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              Reel
            </button>
          </div>

          {mode !== "launcher" && (
            <>
              <div className="mx-0.5 h-4 w-px bg-zinc-800" />
              <Button onClick={() => void runAction("Added Rect", () => ronaBridge.addNode("rect"))}>
                <HugeiconsIcon icon={SquareIcon} size={13} strokeWidth={1.8} /> Rect
              </Button>
              <Button onClick={() => void runAction("Added Ellipse", () => ronaBridge.addNode("ellipse"))}>
                <HugeiconsIcon icon={CircleIcon} size={13} strokeWidth={1.8} /> Ellipse
              </Button>
              <Button onClick={() => void runAction("Added Text", () => ronaBridge.addNode("text"))}>
                <HugeiconsIcon icon={TextIcon} size={13} strokeWidth={1.8} /> Text
              </Button>
              <Button
                onClick={() => {
                  void (async () => {
                    try {
                      const paths = await ronaBridge.pickOpenMedia();
                      for (const p of paths) {
                        await runAction(`Imported: ${p.split(/[\\/]/).pop()}`, () =>
                          ronaBridge.importMedia(p)
                        );
                      }
                    } catch (err) {
                      setStatus(`Import error: ${err}`);
                    }
                  })();
                }}
              >
                <HugeiconsIcon icon={Image01Icon} size={13} strokeWidth={1.8} /> Media
              </Button>
            </>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1">
          <Button
            size="icon"
            variant={aiOpen ? "active" : "default"}
            title="AI Command (Ctrl+K)"
            onClick={() => setAiOpen((v) => !v)}
          >
            <HugeiconsIcon icon={SparklesIcon} size={14} strokeWidth={1.8} />
          </Button>

          <div className="mx-0.5 h-4 w-px bg-zinc-800" />

          <Button
            size="icon"
            disabled={!state?.can_undo}
            title="Undo (Ctrl+Z)"
            onClick={() => void runAction("Undo", () => ronaBridge.undo())}
          >
            <HugeiconsIcon icon={UndoIcon} size={14} strokeWidth={1.8} />
          </Button>
          <Button
            size="icon"
            disabled={!state?.can_redo}
            title="Redo (Ctrl+Shift+Z)"
            onClick={() => void runAction("Redo", () => ronaBridge.redo())}
          >
            <HugeiconsIcon icon={RedoIcon} size={14} strokeWidth={1.8} />
          </Button>

          <div className="mx-0.5 h-4 w-px bg-zinc-800" />

          <Button
            size="icon"
            title="Open .rona (Ctrl+O)"
            onClick={() => {
              void (async () => {
                const p = await ronaBridge.pickOpenProject();
                if (p) {
                  await runAction(`Opened: ${p}`, () => ronaBridge.openProject(p));
                  setMode("forma");
                }
              })();
            }}
          >
            <HugeiconsIcon icon={FolderOpenIcon} size={14} strokeWidth={1.8} />
          </Button>
          <Button
            size="icon"
            title="Save .rona (Ctrl+S)"
            onClick={() => {
              void (async () => {
                const p = state?.project_path ?? (await ronaBridge.pickSaveProject("project.rona"));
                if (p) await runAction(`Saved: ${p}`, () => ronaBridge.saveProject(p));
              })();
            }}
          >
            <HugeiconsIcon icon={Download01Icon} size={14} strokeWidth={1.8} />
          </Button>

          <div className="mx-0.5 h-4 w-px bg-zinc-800" />

          <Button
            size="icon"
            title="Duplicate (Ctrl+D)"
            onClick={() => void runAction("Duplicated", () => ronaBridge.duplicateSelected())}
          >
            <HugeiconsIcon icon={Copy01Icon} size={14} strokeWidth={1.8} />
          </Button>
          <Button
            size="icon"
            title="Group (Ctrl+G)"
            onClick={() => void runAction("Grouped", () => ronaBridge.groupSelected())}
          >
            <HugeiconsIcon icon={Folder01Icon} size={14} strokeWidth={1.8} />
          </Button>
          <Button
            size="icon"
            title="Ungroup (Ctrl+Shift+G)"
            onClick={() => {
              setActiveCompoundId(null);
              void runAction("Ungrouped", () => ronaBridge.ungroupSelected());
            }}
          >
            <HugeiconsIcon icon={UngroupItemsIcon} size={14} strokeWidth={1.8} />
          </Button>

          <div className="mx-0.5 h-4 w-px bg-zinc-800" />

          <Button
            size="icon"
            title="Scene Settings"
            onClick={() => setSceneOpen(true)}
          >
            <HugeiconsIcon icon={Settings01Icon} size={14} strokeWidth={1.8} />
          </Button>
          <Button
            size="icon"
            title="Preferences & Shortcuts"
            onClick={() => setSettingsOpen(true)}
          >
            <HugeiconsIcon icon={SlidersHorizontalIcon} size={14} strokeWidth={1.8} />
          </Button>

          <div className="mx-0.5 h-4 w-px bg-zinc-800" />

          <Button
            size="icon"
            title="Zoom Out"
            onClick={() =>
              void handleInput({
                type: "zoom_at",
                pos: {
                  x: (state?.camera.viewport_w ?? 800) / 2,
                  y: (state?.camera.viewport_h ?? 500) / 2,
                },
                factor: 0.833,
              })
            }
          >
            <HugeiconsIcon icon={ZoomOutAreaIcon} size={14} strokeWidth={1.8} />
          </Button>
          <Button size="sm" title="Fit Scene (0)" onClick={() => void handleInput({ type: "fit_scene", padding_px: 32 })}>
            Fit
          </Button>
          <Button
            size="icon"
            title="Zoom In"
            onClick={() =>
              void handleInput({
                type: "zoom_at",
                pos: {
                  x: (state?.camera.viewport_w ?? 800) / 2,
                  y: (state?.camera.viewport_h ?? 500) / 2,
                },
                factor: 1.2,
              })
            }
          >
            <HugeiconsIcon icon={ZoomInAreaIcon} size={14} strokeWidth={1.8} />
          </Button>
          <Button
            size="icon"
            title="Toggle Magnet Snapping"
            variant={state?.snap_enabled ? "active" : "default"}
            onClick={() =>
              void runAction("Magnet toggled", () =>
                ronaBridge.setSnapEnabled(!(state?.snap_enabled ?? true))
              )
            }
          >
            <HugeiconsIcon icon={MagnetIcon} size={14} strokeWidth={1.8} />
          </Button>
          <Button
            variant="danger"
            size="icon"
            title="Delete (Del)"
            onClick={() => void runAction("Deleted", () => ronaBridge.deleteSelected())}
          >
            <HugeiconsIcon icon={Delete02Icon} size={14} strokeWidth={1.8} />
          </Button>

          <div className="mx-0.5 h-4 w-px bg-zinc-800" />

          <select
            disabled={exporting}
            className="h-7 cursor-pointer rounded-md border border-blue-500 bg-blue-600 px-2 text-xs font-medium text-white disabled:opacity-60"
            value=""
            onChange={(e) => {
              const ex = e.target.value as ExportFormat | "";
              if (!ex) return;
              void (async () => {
                if (!ronaBridge.isAvailable()) {
                  setExportFormat(ex);
                  return;
                }
                const targetPath = await ronaBridge.pickExportTarget(ex);
                if (!targetPath) return;
                setExporting(true);
                setStatus(`Exporting ${ex.toUpperCase()}...`);
                try {
                  if (ex === "png") {
                    setStatus(`PNG: ${await ronaBridge.exportPng(targetPath)}`);
                  } else if (ex === "wav") {
                    setStatus(`WAV: ${await ronaBridge.exportWav(targetPath)}`);
                  } else if (ex === "mp4") {
                    setStatus(`MP4: ${await ronaBridge.exportMp4(targetPath)}`);
                  } else if (ex === "seq") {
                    const r = await ronaBridge.exportImageSequence(targetPath);
                    setStatus(`Exported ${r.frames} frames @ ${r.fps}fps`);
                  }
                } catch (err) {
                  setStatus(`Export error: ${err}`);
                } finally {
                  setExporting(false);
                }
              })();
            }}
          >
            <option value="" className="bg-zinc-900 text-zinc-100">
              {exporting ? "Exporting..." : "Export..."}
            </option>
            <option value="png" className="bg-zinc-900 text-zinc-100">
              Export PNG
            </option>
            <option value="mp4" className="bg-zinc-900 text-zinc-100">
              Export Video MP4
            </option>
            <option value="wav" className="bg-zinc-900 text-zinc-100">
              Export Audio WAV
            </option>
            <option value="seq" className="bg-zinc-900 text-zinc-100">
              Export PNG Sequence
            </option>
          </select>
          <Button
            size="icon"
            title="Reset Demo"
            onClick={() => {
              setActiveCompoundId(null);
              setCurveMode(false);
              void runAction("Demo reset", () => ronaBridge.resetDemo());
            }}
          >
            <HugeiconsIcon icon={RefreshIcon} size={14} strokeWidth={1.8} />
          </Button>
        </div>
      </header>

      {mode === "launcher" ? (
        <LauncherView
          recent={state?.recent_projects ?? []}
          templates={state?.templates ?? []}
          onStartMode={(m) => setMode(m)}
          onOpenProject={(p) => {
            void (async () => {
              const target = p ?? (await ronaBridge.pickOpenProject());
              if (target) {
                await runAction(`Opened: ${target}`, () => ronaBridge.openProject(target));
                setMode("forma");
              }
            })();
          }}
          onApplyTemplate={(tid, m) => {
            setActiveCompoundId(null);
            void runAction("Template applied", () => ronaBridge.applyTemplate(tid));
            setMode(m);
          }}
        />
      ) : (
        <>
          <main className="flex min-h-0 flex-1 overflow-hidden">
            <LayersAndMedia
              state={state}
              onSelect={(ids) => void handleInput({ type: "select_nodes", ids })}
              onToggleVisible={(id, visible) =>
                void runAction("Visibility updated", () => ronaBridge.updateNode(id, { visible }))
              }
              onToggleLock={(id, locked) =>
                void runAction("Lock updated", () => ronaBridge.updateNode(id, { locked }))
              }
              onReorder={(id, targetIndex) =>
                void runAction("Reordered", () => ronaBridge.reorderNode(id, targetIndex))
              }
              onAddNode={(kind, name) =>
                void runAction(`Added ${kind}`, () => ronaBridge.addNode(kind, name ?? null))
              }
              onApplyTemplate={(tid) => {
                setActiveCompoundId(null);
                void runAction("Template applied", () => ronaBridge.applyTemplate(tid));
              }}
              onApplyBrandColor={(hex) => {
                const sel = state?.selected ?? [];
                if (sel.length === 1)
                  void runAction(`Applied ${hex}`, () =>
                    ronaBridge.updateNode(sel[0], { fill_hex: hex })
                  );
              }}
              onSaveBrandKit={(kit) => void ronaBridge.saveBrandKit(kit)}
            />
            <ViewportStage
              state={state}
              statusText={status}
              keymap={settings.keymap}
              onState={setState}
              onInput={handleInput}
            />
            <InspectorPanel
              state={state}
              curveMode={curveMode}
              onUpdateNode={handleUpdateNode}
              onSetTiming={(id, start, duration) =>
                void runAction("Timing updated", () =>
                  ronaBridge.setNodeTiming(id, start, duration)
                )
              }
              onToggleKeyframe={(id) =>
                void runAction("Keyframe toggled", () => ronaBridge.toggleKeyframeAtPlayhead(id))
              }
              onSetKeyframeEasing={(id, time, easing) =>
                void runAction(`Easing: ${easing}`, () =>
                  ronaBridge.setKeyframeEasing(id, time, easing)
                )
              }
            />
          </main>

          <TimelineDock
            state={state}
            activeCompoundId={activeCompoundId}
            curveMode={curveMode}
            onActiveCompoundChange={(gid) => {
              setActiveCompoundId(gid);
              void handleInput({ type: "set_edit_scope", group_id: gid });
            }}
            onCurveModeChange={setCurveMode}
            onPlayToggle={() => {
              if (state) void handleInput({ type: "set_playing", playing: !state.clock.is_playing });
            }}
            onSeek={(time) => handleInput({ type: "seek", time })}
            onSelectNode={(id, additive) => {
              const current = state?.selected ?? [];
              const ids = additive
                ? current.includes(id)
                  ? current.filter((x) => x !== id)
                  : [...current, id]
                : [id];
              void handleInput({ type: "select_nodes", ids });
            }}
            onSplitSelected={() => {
              const sel = state?.selected ?? [];
              if (sel.length === 1)
                void runAction("Split clip", () => ronaBridge.splitNodeAtPlayhead(sel[0]));
            }}
            onDuplicateSelected={() =>
              void runAction("Duplicated", () => ronaBridge.duplicateSelected())
            }
            onDeleteSelected={() => void runAction("Deleted", () => ronaBridge.deleteSelected())}
            onGroupSelected={() => void runAction("Grouped", () => ronaBridge.groupSelected())}
            onUngroupSelected={() =>
              void runAction("Ungrouped", () => ronaBridge.ungroupSelected())
            }
            onAddAdjustment={() => {
              const firstFx = state?.catalog?.[0]?.id;
              void runAction("Added Adjustment", () =>
                ronaBridge.addNode(firstFx ? `effect:${firstFx}` : "rect", "Adjustment")
              );
            }}
            onToggleVisible={(id, visible) =>
              void runAction("Visibility updated", () => ronaBridge.updateNode(id, { visible }))
            }
            onToggleLock={(id, locked) =>
              void runAction("Lock updated", () => ronaBridge.updateNode(id, { locked }))
            }
            onSetTiming={(id, start, duration) =>
              runAction("Clip updated", () => ronaBridge.setNodeTiming(id, start, duration))
            }
            onToggleKeyframe={(id) =>
              void runAction("Keyframe toggled", () => ronaBridge.toggleKeyframeAtPlayhead(id))
            }
            onMoveKeyframe={(id, fromTime, toTime) =>
              runAction("Keyframe moved", () =>
                ronaBridge.moveKeyframe(id, fromTime, toTime)
              )
            }
            onSetKeyframeEasing={(id, time, easing) =>
              void runAction(`Easing: ${easing}`, () =>
                ronaBridge.setKeyframeEasing(id, time, easing)
              )
            }
            onReorderVideoClip={(id, targetIndex) =>
              runAction("Video reordered", () =>
                ronaBridge.reorderVideoClip(id, targetIndex)
              )
            }
          />
        </>
      )}

      <SceneSettingsDialog
        open={sceneOpen}
        onOpenChange={setSceneOpen}
        state={state}
        onApply={(patch) => void runAction("Scene updated", () => ronaBridge.updateSceneSettings(patch))}
      />
      <SettingsDialog
        open={settingsOpen}
        onOpenChange={setSettingsOpen}
        settings={settings}
        onSave={(next) => {
          setSettings(next);
          void ronaBridge.saveSettings(next).catch(() => {});
          const seq = ++stateSeqRef.current;
          void ronaBridge
            .setSnapConfig(next.snap_threshold_px, next.angle_magnet_deg)
            .then((st) => applyState(seq, st))
            .catch(() => {});
          setStatus("Settings saved");
        }}
      />
      <ExportDialog
        format={exportFormat}
        exporting={exporting}
        onClose={() => setExportFormat(null)}
        onConfirm={async (fmt, targetPath) => {
          setExporting(true);
          setStatus(`Exporting ${fmt.toUpperCase()}...`);
          try {
            if (fmt === "png") {
              setStatus(`PNG: ${await ronaBridge.exportPng(targetPath)}`);
            } else if (fmt === "wav") {
              setStatus(`WAV: ${await ronaBridge.exportWav(targetPath)}`);
            } else if (fmt === "mp4") {
              setStatus(`MP4: ${await ronaBridge.exportMp4(targetPath)}`);
            } else if (fmt === "seq") {
              const r = await ronaBridge.exportImageSequence(targetPath);
              setStatus(`Exported ${r.frames} frames @ ${r.fps}fps`);
            }
            setExportFormat(null);
          } catch (err) {
            setStatus(`Export error: ${err}`);
          } finally {
            setExporting(false);
          }
        }}
      />
      <AssistantPanel
        open={aiOpen}
        onClose={() => setAiOpen(false)}
        onRun={async (prompt) => {
          const seq = ++stateSeqRef.current;
          const res = await ronaBridge.runAiCommand(prompt);
          applyState(seq, res.state);
          setStatus(res.message);
          return res.message;
        }}
      />
    </div>
  );
}
