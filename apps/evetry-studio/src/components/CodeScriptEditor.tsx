import { useEffect, useRef } from "react";
import {
  autocompletion,
  closeBrackets,
  closeBracketsKeymap,
  completionKeymap,
  type Completion,
  type CompletionContext,
  type CompletionResult,
} from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { javascript } from "@codemirror/lang-javascript";
import {
  bracketMatching,
  defaultHighlightStyle,
  HighlightStyle,
  indentOnInput,
  syntaxHighlighting,
} from "@codemirror/language";
import { linter, lintGutter, type Diagnostic } from "@codemirror/lint";
import { Compartment, EditorState } from "@codemirror/state";
import {
  drawSelection,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
  placeholder as cmPlaceholder,
} from "@codemirror/view";
import { tags } from "@lezer/highlight";
import { ronaBridge } from "../lib/rona-bridge";
import type {
  LayerSummary,
  ScriptCatalog,
  ScriptEffectDoc,
  ScriptParamDoc,
  ScriptSymbolDoc,
} from "../lib/rona-types";

export interface CodeScriptEditorProps {
  value: string;
  onCommit: (nextValue: string) => void;
  onChange?: (nextValue: string) => void;
  onRun?: (currentValue: string) => void;
  layers?: LayerSummary[];
  placeholder?: string;
  minHeight?: number;
  fullHeight?: boolean;
  className?: string;
}

function flattenLayers(layers: LayerSummary[]): LayerSummary[] {
  const out: LayerSummary[] = [];
  const walk = (list: LayerSummary[]) => {
    for (const item of list) {
      out.push(item);
      if (item.children?.length) walk(item.children);
    }
  };
  walk(layers);
  return out;
}

function symbolToCompletion(s: ScriptSymbolDoc, boost = 0): Completion {
  return {
    label: s.name,
    type:
      s.kind === "method" || s.kind === "function"
        ? "method"
        : s.kind === "namespace"
          ? "namespace"
          : s.kind === "variable"
            ? "variable"
            : "property",
    detail: s.detail,
    info: s.doc,
    apply: s.insert_text ?? s.name,
    boost,
  };
}

function paramDefaultSnippet(p: ScriptParamDoc): string {
  const v = p.default_value;
  if (typeof v === "string") return `${p.key}: ${JSON.stringify(v)}`;
  if (typeof v === "number" || typeof v === "boolean") return `${p.key}: ${String(v)}`;
  if (Array.isArray(v)) return `${p.key}: [${v.join(", ")}]`;
  return `${p.key}: null`;
}

function effectInfoText(e: ScriptEffectDoc): string {
  const paramList = e.params
    .map((p) => {
      const range =
        p.min != null && p.max != null
          ? ` [${p.min}..${p.max}${p.unit ? p.unit : ""}]`
          : "";
      return `• ${p.key}: ${p.kind} = ${JSON.stringify(p.default_value)}${range}`;
    })
    .join("\n");
  return `${e.label} (${e.category} · ${e.domain})\n${paramList || "Tanpa parameter"}`;
}

/** Mengumpulkan variabel lokal yang di-assign dari `scene.querySelector(...)` atau `scene.createNode(...)`. */
function collectNodeVarNames(docText: string): Set<string> {
  const names = new Set<string>(["node", "root", "parent"]);
  const re =
    /\b(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*=\s*scene\.(?:querySelector|getElementById|createNode)\s*\(/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(docText)) !== null) {
    names.add(m[1]);
  }
  const cloneRe = /\b(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*=\s*[A-Za-z_$][\w$]*\.clone\s*\(/g;
  while ((m = cloneRe.exec(docText)) !== null) {
    names.add(m[1]);
  }
  return names;
}

/** Mengumpulkan kunci input yang dideklarasikan lewat `scene.defineInputs({...})` atau `scene.inputs.<type>("key", ...)`. */
function collectDeclaredInputKeys(docText: string): string[] {
  const keys = new Set<string>();
  const callRe = /scene\.inputs\.(?:text|number|color|boolean|select|asset)\s*\(\s*["']([^"']+)["']/g;
  let m: RegExpExecArray | null;
  while ((m = callRe.exec(docText)) !== null) {
    keys.add(m[1]);
  }
  const defRe = /scene\.defineInputs\s*\(\s*\{([\s\S]*?)\}\s*\)/g;
  while ((m = defRe.exec(docText)) !== null) {
    const body = m[1];
    const keyRe = /^\s*([A-Za-z_$][\w$]*)\s*:/gm;
    let km: RegExpExecArray | null;
    while ((km = keyRe.exec(body)) !== null) {
      keys.add(km[1]);
    }
  }
  return Array.from(keys);
}

/** Mendeteksi apakah kursor berada di dalam blok `params: { ... }` dari suatu `effectId`. */
function detectActiveEffectId(beforeCursor: string): string | null {
  // Cari pola terdekat: effectId: "base:..." atau addEffect("base:...", { ...
  const tail = beforeCursor.slice(-600);
  const openBraces = (tail.match(/\{/g) || []).length;
  const closeBraces = (tail.match(/\}/g) || []).length;
  if (openBraces <= closeBraces) return null;

  const paramsMatch = tail.match(
    /effectId\s*:\s*["']((?:base|vendor):[^"']+)["'][\s\S]*?params\s*:\s*\{[^}]*$/
  );
  if (paramsMatch) return paramsMatch[1];

  const addEffectMatch = tail.match(
    /addEffect\s*\(\s*["']((?:base|vendor):[^"']+)["']\s*,\s*\{[^}]*$/
  );
  if (addEffectMatch) return addEffectMatch[1];

  return null;
}

function buildCompletionSource(
  catalogRef: React.MutableRefObject<ScriptCatalog | null>,
  layersRef: React.MutableRefObject<LayerSummary[]>
) {
  return (context: CompletionContext): CompletionResult | null => {
    const catalog = catalogRef.current;
    if (!catalog) return null;

    const docText = context.state.doc.toString();
    const pos = context.pos;
    const before = docText.slice(0, pos);
    const line = context.state.doc.lineAt(pos);
    const lineBefore = line.text.slice(0, pos - line.from);

    // 1. String context: querySelector("...") / querySelectorAll("...")
    const selMatch = lineBefore.match(
      /querySelector(?:All)?\s*\(\s*["']([^"']*)$/
    );
    if (selMatch) {
      const typed = selMatch[1];
      const tokenMatch = typed.match(/([#.\w-]*)$/);
      const prefix = tokenMatch ? tokenMatch[1] : "";
      const from = pos - prefix.length;

      const flat = flattenLayers(layersRef.current);
      const options: Completion[] = [];
      const seen = new Set<string>();

      for (const l of flat) {
        if (l.name) {
          const idSel = `#${l.name}`;
          if (!seen.has(idSel)) {
            seen.add(idSel);
            options.push({
              label: idSel,
              type: "variable",
              detail: l.kind,
              info: `Layer "${l.name}" (${l.kind})`,
              boost: 20,
            });
          }
        }
        if (l.role) {
          const roleSel = `.${l.role}`;
          if (!seen.has(roleSel)) {
            seen.add(roleSel);
            options.push({
              label: roleSel,
              type: "class",
              detail: "role",
              info: `Node dengan role "${l.role}"`,
              boost: 15,
            });
          }
        }
      }
      for (const t of catalog.node_types) {
        if (!seen.has(t)) {
          seen.add(t);
          options.push({
            label: t,
            type: "type",
            detail: "tag",
            info: `Selector tipe node <${t}>`,
            boost: 5,
          });
        }
      }
      return { from, options, validFor: /^[#.\w-]*$/ };
    }

    // 2. String context: createNode("...")
    const createMatch = lineBefore.match(/createNode\s*\(\s*["']([\w-]*)$/);
    if (createMatch) {
      const from = pos - createMatch[1].length;
      return {
        from,
        options: catalog.node_types.map((t) => ({
          label: t,
          type: "type",
          detail: "node type",
          info: `Buat node baru bertipe "${t}"`,
        })),
        validFor: /^[\w-]*$/,
      };
    }

    // 3. String context: effectId: "..." / addEffect("...") / "base:..." / "vendor:..."
    const effectStrMatch =
      lineBefore.match(/(?:effectId\s*:\s*|addEffect\s*\(\s*)["']([^"']*)$/) ||
      lineBefore.match(/["']((?:base|vendor):[^"']*)$/);
    if (effectStrMatch) {
      const from = pos - effectStrMatch[1].length;
      return {
        from,
        options: catalog.effects.map((e) => ({
          label: e.id,
          type: "constant",
          detail: `${e.label} (${e.domain})`,
          info: effectInfoText(e),
          boost: e.id.startsWith("vendor:") ? 12 : 10,
        })),
        validFor: /^[\w:/-]*$/,
      };
    }

    // 4. String context: transition: "..." / transitionId: "..."
    const transMatch = lineBefore.match(/transition(?:Id)?\s*:\s*["']([^"']*)$/);
    if (transMatch) {
      const from = pos - transMatch[1].length;
      return {
        from,
        options: catalog.transitions.map((tr) => ({
          label: tr.id,
          type: "constant",
          detail: tr.label,
          info: `${tr.label} — params: ${tr.params.map((p) => p.key).join(", ") || "-"}`,
        })),
        validFor: /^[\w:/-]*$/,
      };
    }

    // 5. Effect params: { ... } — autocomplete kunci ParamSchema sesuai effectId
    const activeEffectId = detectActiveEffectId(before);
    if (activeEffectId) {
      const effect = catalog.effects.find((e) => e.id === activeEffectId);
      if (effect && effect.params.length > 0) {
        const keyWord = context.matchBefore(/[\w$]*$/);
        if (keyWord && (keyWord.from < keyWord.to || context.explicit)) {
          return {
            from: keyWord.from,
            options: effect.params.map((p) => ({
              label: p.key,
              type: "property",
              detail: `${p.kind}${p.unit ? ` (${p.unit})` : ""}`,
              info: `${p.label} — default: ${JSON.stringify(p.default_value)}${
                p.min != null && p.max != null ? ` [${p.min}..${p.max}]` : ""
              }`,
              apply: paramDefaultSnippet(p),
              boost: 30,
            })),
            validFor: /^[\w$]*$/,
          };
        }
      }
    }

    // 6. Member access: a.b.c
    const memberMatch = lineBefore.match(/([A-Za-z_$][\w$]*(?:\.[A-Za-z_$][\w$]*)*)\.([\w$]*)$/);
    if (memberMatch) {
      const chain = memberMatch[1];
      const typed = memberMatch[2];
      const from = pos - typed.length;

      if (chain === "scene") {
        return {
          from,
          options: catalog.scene_members.map((s) => symbolToCompletion(s, 15)),
          validFor: /^[\w$]*$/,
        };
      }
      if (chain === "scene.inputs") {
        return {
          from,
          options: catalog.inputs_members.map((s) => symbolToCompletion(s, 15)),
          validFor: /^[\w$]*$/,
        };
      }
      if (chain === "ease") {
        return {
          from,
          options: catalog.ease_members.map((s) => symbolToCompletion(s, 15)),
          validFor: /^[\w$]*$/,
        };
      }
      if (chain === "inputs") {
        const declared = collectDeclaredInputKeys(docText);
        if (declared.length > 0) {
          return {
            from,
            options: declared.map((k) => ({
              label: k,
              type: "property",
              detail: "scene input",
              info: `Nilai input "${k}" yang dideklarasikan di skrip`,
              boost: 20,
            })),
            validFor: /^[\w$]*$/,
          };
        }
      }

      const parts = chain.split(".");
      const last = parts[parts.length - 1];
      if (catalog.sub_members[last]) {
        return {
          from,
          options: catalog.sub_members[last].map((s) => symbolToCompletion(s, 15)),
          validFor: /^[\w$]*$/,
        };
      }

      const nodeVars = collectNodeVarNames(docText);
      if (parts.length === 1 && nodeVars.has(parts[0])) {
        return {
          from,
          options: catalog.node_members.map((s) => symbolToCompletion(s, 15)),
          validFor: /^[\w$]*$/,
        };
      }
      if (last === "parent" || last === "root" || last === "firstChild" || last === "lastChild") {
        return {
          from,
          options: catalog.node_members.map((s) => symbolToCompletion(s, 12)),
          validFor: /^[\w$]*$/,
        };
      }
    }

    // 7. Top-level globals & helper functions
    const word = context.matchBefore(/[A-Za-z_$][\w$]*$/);
    if (!word && !context.explicit) return null;
    if (word && word.from === word.to && !context.explicit) return null;

    return {
      from: word ? word.from : pos,
      options: catalog.globals.map((s) => symbolToCompletion(s, 10)),
      validFor: /^[\w$]*$/,
    };
  };
}

const ronaDarkHighlight = HighlightStyle.define([
  { tag: tags.keyword, color: "#c084fc" },
  { tag: [tags.name, tags.deleted, tags.character, tags.macroName], color: "#e4e4e7" },
  { tag: [tags.propertyName], color: "#93c5fd" },
  { tag: [tags.function(tags.variableName), tags.labelName], color: "#818cf8" },
  { tag: [tags.color, tags.constant(tags.name), tags.standard(tags.name)], color: "#fbbf24" },
  { tag: [tags.definition(tags.name), tags.separator], color: "#fafafa" },
  { tag: [tags.number, tags.changed, tags.annotation, tags.modifier, tags.self, tags.namespace], color: "#fb923c" },
  { tag: [tags.typeName, tags.className], color: "#34d399" },
  { tag: [tags.operator, tags.operatorKeyword], color: "#a1a1aa" },
  { tag: [tags.string, tags.special(tags.string)], color: "#86efac" },
  { tag: [tags.meta, tags.comment], color: "#63636e", fontStyle: "italic" },
  { tag: tags.bool, color: "#f472b6" },
  { tag: tags.invalid, color: "#f87171" },
]);

const ronaEditorTheme = EditorView.theme(
  {
    "&": {
      backgroundColor: "#111114",
      color: "#fafafa",
      fontSize: "11px",
      fontFamily: "ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace",
      borderRadius: "6px",
      border: "1px solid #202026",
      overflow: "hidden",
    },
    "&.cm-focused": {
      outline: "none",
      borderColor: "#3f3f46",
    },
    ".cm-scroller": {
      fontFamily: "inherit",
      lineHeight: "1.55",
      maxHeight: "320px",
      overflow: "auto",
    },
    ".cm-content": {
      caretColor: "#fafafa",
      padding: "8px 0",
    },
    ".cm-line": {
      padding: "0 10px",
    },
    ".cm-gutters": {
      backgroundColor: "#0e0e11",
      color: "#52525b",
      borderRight: "1px solid #1c1c22",
      fontSize: "10px",
    },
    ".cm-activeLineGutter": {
      backgroundColor: "#18181d",
      color: "#a1a1aa",
    },
    ".cm-activeLine": {
      backgroundColor: "rgba(255, 255, 255, 0.035)",
    },
    ".cm-selectionBackground, ::selection": {
      backgroundColor: "rgba(255, 255, 255, 0.14) !important",
    },
    ".cm-cursor": {
      borderLeftColor: "#fafafa",
    },
    ".cm-placeholder": {
      color: "#52525b",
    },
    ".cm-tooltip": {
      backgroundColor: "#141417",
      border: "1px solid #2a2a33",
      borderRadius: "6px",
      color: "#e4e4e7",
      boxShadow: "0 8px 24px rgba(0, 0, 0, 0.55)",
      fontSize: "11px",
    },
    ".cm-tooltip-autocomplete > ul": {
      fontFamily: "ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace",
      maxHeight: "200px",
    },
    ".cm-tooltip-autocomplete > ul > li": {
      padding: "3px 8px",
    },
    ".cm-tooltip-autocomplete > ul > li[aria-selected]": {
      backgroundColor: "#27272a",
      color: "#fafafa",
    },
    ".cm-completionDetail": {
      color: "#8a8a93",
      marginLeft: "8px",
      fontSize: "10px",
    },
    ".cm-tooltip-autocomplete > ul > li[aria-selected] .cm-completionDetail": {
      color: "#a1a1aa",
    },
    ".cm-completionInfo": {
      backgroundColor: "#121216",
      borderLeft: "1px solid #202026",
      color: "#d4d4d8",
      padding: "6px 8px",
      fontSize: "10.5px",
      whiteSpace: "pre-wrap",
      maxWidth: "240px",
    },
    ".cm-lintRange-error": {
      backgroundImage: "none",
      textDecoration: "underline wavy #ef4444",
    },
    ".cm-diagnostic-error": {
      borderLeft: "3px solid #ef4444",
      padding: "4px 8px",
      color: "#fca5a5",
    },
  },
  { dark: true }
);

export function CodeScriptEditor({
  value,
  onCommit,
  onChange,
  onRun,
  layers = [],
  placeholder = '// Root: scene (DOM Tree)\n// const el = scene.querySelector("#Title");\n// node.transform.rotation = t * 45;',
  minHeight = 148,
  fullHeight = false,
  className,
}: CodeScriptEditorProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const catalogRef = useRef<ScriptCatalog | null>(null);
  const layersRef = useRef<LayerSummary[]>(layers);
  const onCommitRef = useRef(onCommit);
  const onChangeRef = useRef(onChange);
  const onRunRef = useRef(onRun);
  const lastCommittedRef = useRef(value);
  const placeholderComp = useRef(new Compartment());

  layersRef.current = layers;
  onCommitRef.current = onCommit;
  onChangeRef.current = onChange;
  onRunRef.current = onRun;

  useEffect(() => {
    let alive = true;
    void ronaBridge.getScriptCatalog().then((cat) => {
      if (alive) catalogRef.current = cat;
    });
    return () => {
      alive = false;
    };
  }, []);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;

    const boaLinter = linter(
      async (view): Promise<Diagnostic[]> => {
        const src = view.state.doc.toString();
        if (!src.trim()) return [];
        try {
          const res = await ronaBridge.validateScript(src);
          if (res.ok) return [];
          const lineNo = Math.max(
            1,
            Math.min(res.line ?? 1, view.state.doc.lines)
          );
          const line = view.state.doc.line(lineNo);
          const colOffset = Math.max(0, (res.column ?? 1) - 1);
          const from = Math.min(line.from + colOffset, line.to);
          const to = Math.min(Math.max(from + 1, line.to), view.state.doc.length);
          return [
            {
              from,
              to: Math.max(from, to),
              severity: "error",
              message: res.message ?? "Script syntax error",
            },
          ];
        } catch {
          return [];
        }
      },
      { delay: 380 }
    );

    const state = EditorState.create({
      doc: value,
      extensions: [
        lineNumbers(),
        highlightActiveLineGutter(),
        highlightActiveLine(),
        history(),
        drawSelection(),
        indentOnInput(),
        bracketMatching(),
        closeBrackets(),
        javascript(),
        syntaxHighlighting(ronaDarkHighlight),
        syntaxHighlighting(defaultHighlightStyle, { fallback: true }),
        EditorView.lineWrapping,
        ronaEditorTheme,
        fullHeight
          ? EditorView.theme({
              "&": {
                height: "100%",
                border: "none",
                borderRadius: "0",
              },
              ".cm-scroller": {
                height: "100%",
                maxHeight: "none",
                minHeight: "0",
              },
            })
          : EditorView.theme({
              ".cm-scroller": { minHeight: `${minHeight}px` },
            }),
        placeholderComp.current.of(cmPlaceholder(placeholder)),
        autocompletion({
          override: [buildCompletionSource(catalogRef, layersRef)],
          activateOnTyping: true,
          icons: false,
        }),
        lintGutter(),
        boaLinter,
        keymap.of([
          {
            key: "Mod-Enter",
            run: (view) => {
              const current = view.state.doc.toString();
              lastCommittedRef.current = current;
              onCommitRef.current(current);
              onRunRef.current?.(current);
              return true;
            },
          },
          ...closeBracketsKeymap,
          ...defaultKeymap,
          ...historyKeymap,
          ...completionKeymap,
          indentWithTab,
        ]),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            onChangeRef.current?.(update.state.doc.toString());
          }
        }),
        EditorView.domEventHandlers({
          blur: (_ev, view) => {
            const current = view.state.doc.toString();
            if (current !== lastCommittedRef.current) {
              lastCommittedRef.current = current;
              onCommitRef.current(current);
            }
          },
        }),
      ],
    });

    const view = new EditorView({ state, parent: host });
    viewRef.current = view;

    return () => {
      const current = view.state.doc.toString();
      if (current !== lastCommittedRef.current) {
        lastCommittedRef.current = current;
        onCommitRef.current(current);
      }
      view.destroy();
      viewRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Sinkronkan perubahan value dari luar (ganti layer atau klik tombol snippet)
  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const current = view.state.doc.toString();
    if (value !== current) {
      lastCommittedRef.current = value;
      view.dispatch({
        changes: { from: 0, to: current.length, insert: value },
      });
    }
  }, [value]);

  return (
    <div
      ref={hostRef}
      className={className ? `w-full ${className}` : "w-full"}
      aria-label="Scene Script Editor"
    />
  );
}
