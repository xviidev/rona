import { useEffect, useRef } from "react";
import {
  autocompletion,
  closeBrackets,
  closeBracketsKeymap,
  completeFromList,
  completionKeymap,
  snippet,
  type Completion,
  type CompletionContext,
  type CompletionResult,
} from "@codemirror/autocomplete";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { javascript, javascriptLanguage, localCompletionSource, snippets as jsSnippets } from "@codemirror/lang-javascript";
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
  wordWrap?: boolean;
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
    apply: s.insert_text?.includes("${") ? snippet(s.insert_text) : (s.insert_text ?? s.name),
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


const JS_STANDARD_GLOBALS: Completion[] = [
  { label: "console", type: "namespace", detail: "built-in", info: "Console logging (log, info, warn, error, dir, table)" },
  { label: "Math", type: "namespace", detail: "built-in", info: "Standard JavaScript Math object" },
  { label: "JSON", type: "namespace", detail: "built-in", info: "JSON.parse / JSON.stringify" },
  { label: "Object", type: "namespace", detail: "built-in", info: "Standard JavaScript Object utilities" },
  { label: "Array", type: "namespace", detail: "built-in", info: "Standard JavaScript Array utilities" },
  { label: "Number", type: "namespace", detail: "built-in", info: "Number utilities & constants" },
  { label: "String", type: "namespace", detail: "built-in", info: "String utilities" },
  { label: "Boolean", type: "function", detail: "built-in" },
  { label: "Date", type: "class", detail: "built-in", info: "Date & timestamp utilities" },
  { label: "Map", type: "class", detail: "built-in" },
  { label: "Set", type: "class", detail: "built-in" },
  { label: "RegExp", type: "class", detail: "built-in" },
  { label: "Promise", type: "class", detail: "built-in" },
  { label: "Reflect", type: "namespace", detail: "built-in" },
  { label: "Error", type: "class", detail: "built-in" },
  { label: "parseInt", type: "function", detail: "(str, radix?)", apply: "parseInt(" },
  { label: "parseFloat", type: "function", detail: "(str)", apply: "parseFloat(" },
  { label: "isNaN", type: "function", detail: "(v)", apply: "isNaN(" },
  { label: "isFinite", type: "function", detail: "(v)", apply: "isFinite(" },
  { label: "encodeURIComponent", type: "function", detail: "(str)", apply: "encodeURIComponent(" },
  { label: "decodeURIComponent", type: "function", detail: "(str)", apply: "decodeURIComponent(" },
];

const JS_MEMBER_MAP: Record<string, Completion[]> = {
  Math: [
    "PI", "E", "LN2", "LN10", "SQRT2", "abs", "acos", "asin", "atan", "atan2", "cbrt", "ceil",
    "cos", "exp", "floor", "fround", "hypot", "imul", "log", "log10", "log2", "max", "min",
    "pow", "random", "round", "sign", "sin", "sqrt", "tan", "tanh", "trunc",
  ].map((m) => ({
    label: m,
    type: m === m.toUpperCase() ? "constant" : "method",
    detail: m === m.toUpperCase() ? "number" : `Math.${m}()`,
    apply: m === m.toUpperCase() ? m : `${m}(`,
    boost: 25,
  })),
  console: [
    { label: "log", type: "method", detail: "(...args)", info: "Print values to the Script Console", apply: "log(", boost: 30 },
    { label: "info", type: "method", detail: "(...args)", info: "Print info log", apply: "info(", boost: 25 },
    { label: "warn", type: "method", detail: "(...args)", info: "Print warning log", apply: "warn(", boost: 25 },
    { label: "error", type: "method", detail: "(...args)", info: "Print error log", apply: "error(", boost: 25 },
    { label: "dir", type: "method", detail: "(obj)", info: "Inspect object properties", apply: "dir(", boost: 20 },
    { label: "table", type: "method", detail: "(data)", info: "Print tabular data", apply: "table(", boost: 18 },
    { label: "assert", type: "method", detail: "(cond, ...args)", apply: "assert(", boost: 15 },
    { label: "time", type: "method", detail: "(label?)", apply: "time(", boost: 15 },
    { label: "timeEnd", type: "method", detail: "(label?)", apply: "timeEnd(", boost: 15 },
    { label: "count", type: "method", detail: "(label?)", apply: "count(", boost: 15 },
    { label: "clear", type: "method", detail: "()", apply: "clear()", boost: 15 },
  ],
  JSON: [
    { label: "stringify", type: "method", detail: "(value, replacer?, space?)", info: "Serialize JS value to JSON string", apply: "stringify(", boost: 30 },
    { label: "parse", type: "method", detail: "(text, reviver?)", info: "Parse JSON string into JS value", apply: "parse(", boost: 30 },
  ],
  Object: [
    { label: "keys", type: "method", detail: "(obj) => string[]", apply: "keys(", boost: 28 },
    { label: "values", type: "method", detail: "(obj) => any[]", apply: "values(", boost: 28 },
    { label: "entries", type: "method", detail: "(obj) => [string, any][]", apply: "entries(", boost: 28 },
    { label: "assign", type: "method", detail: "(target, ...sources)", apply: "assign(", boost: 28 },
    { label: "fromEntries", type: "method", detail: "(iterable)", apply: "fromEntries(", boost: 24 },
    { label: "hasOwn", type: "method", detail: "(obj, prop) => boolean", apply: "hasOwn(", boost: 22 },
    { label: "freeze", type: "method", detail: "(obj)", apply: "freeze(", boost: 20 },
    { label: "create", type: "method", detail: "(proto, props?)", apply: "create(", boost: 18 },
    { label: "is", type: "method", detail: "(a, b) => boolean", apply: "is(", boost: 16 },
    { label: "getOwnPropertyNames", type: "method", detail: "(obj) => string[]", apply: "getOwnPropertyNames(", boost: 15 },
  ],
  Array: [
    { label: "isArray", type: "method", detail: "(value) => boolean", apply: "isArray(", boost: 28 },
    { label: "from", type: "method", detail: "(iterable, mapFn?)", apply: "from(", boost: 26 },
    { label: "of", type: "method", detail: "(...items)", apply: "of(", boost: 22 },
  ],
  Number: [
    { label: "isFinite", type: "method", detail: "(v) => boolean", apply: "isFinite(", boost: 25 },
    { label: "isInteger", type: "method", detail: "(v) => boolean", apply: "isInteger(", boost: 25 },
    { label: "isNaN", type: "method", detail: "(v) => boolean", apply: "isNaN(", boost: 25 },
    { label: "isSafeInteger", type: "method", detail: "(v) => boolean", apply: "isSafeInteger(", boost: 20 },
    { label: "parseFloat", type: "method", detail: "(s) => number", apply: "parseFloat(", boost: 22 },
    { label: "parseInt", type: "method", detail: "(s, radix?) => number", apply: "parseInt(", boost: 22 },
    { label: "MAX_VALUE", type: "constant", detail: "number", boost: 15 },
    { label: "MIN_VALUE", type: "constant", detail: "number", boost: 15 },
    { label: "MAX_SAFE_INTEGER", type: "constant", detail: "number", boost: 15 },
    { label: "EPSILON", type: "constant", detail: "number", boost: 15 },
  ],
  String: [
    { label: "fromCharCode", type: "method", detail: "(...codes)", apply: "fromCharCode(", boost: 22 },
    { label: "fromCodePoint", type: "method", detail: "(...codes)", apply: "fromCodePoint(", boost: 20 },
    { label: "raw", type: "method", detail: "(template, ...subs)", apply: "raw(", boost: 15 },
  ],
  Date: [
    { label: "now", type: "method", detail: "() => number", apply: "now()", boost: 25 },
    { label: "parse", type: "method", detail: "(dateStr) => number", apply: "parse(", boost: 20 },
    { label: "UTC", type: "method", detail: "(year, month, ...)", apply: "UTC(", boost: 18 },
  ],
  Promise: [
    { label: "all", type: "method", detail: "(iterable)", apply: "all(", boost: 24 },
    { label: "allSettled", type: "method", detail: "(iterable)", apply: "allSettled(", boost: 20 },
    { label: "race", type: "method", detail: "(iterable)", apply: "race(", boost: 20 },
    { label: "resolve", type: "method", detail: "(value)", apply: "resolve(", boost: 22 },
    { label: "reject", type: "method", detail: "(reason)", apply: "reject(", boost: 20 },
  ],
  Reflect: [
    { label: "get", type: "method", detail: "(target, prop)", apply: "get(", boost: 20 },
    { label: "set", type: "method", detail: "(target, prop, value)", apply: "set(", boost: 20 },
    { label: "has", type: "method", detail: "(target, prop)", apply: "has(", boost: 20 },
    { label: "ownKeys", type: "method", detail: "(target)", apply: "ownKeys(", boost: 20 },
  ],
};

const JS_COMMON_PROTOTYPE_MEMBERS: Completion[] = [
  { label: "length", type: "property", detail: "number", boost: -20 },
  { label: "map", type: "method", detail: "(fn) => any[]", apply: "map(", boost: -20 },
  { label: "filter", type: "method", detail: "(fn) => any[]", apply: "filter(", boost: -20 },
  { label: "forEach", type: "method", detail: "(fn) => void", apply: "forEach(", boost: -20 },
  { label: "find", type: "method", detail: "(fn)", apply: "find(", boost: -20 },
  { label: "findIndex", type: "method", detail: "(fn) => number", apply: "findIndex(", boost: -20 },
  { label: "reduce", type: "method", detail: "(fn, init?)", apply: "reduce(", boost: -20 },
  { label: "some", type: "method", detail: "(fn) => boolean", apply: "some(", boost: -20 },
  { label: "every", type: "method", detail: "(fn) => boolean", apply: "every(", boost: -20 },
  { label: "includes", type: "method", detail: "(item) => boolean", apply: "includes(", boost: -20 },
  { label: "indexOf", type: "method", detail: "(item) => number", apply: "indexOf(", boost: -20 },
  { label: "slice", type: "method", detail: "(start?, end?)", apply: "slice(", boost: -20 },
  { label: "splice", type: "method", detail: "(start, deleteCount?, ...items)", apply: "splice(", boost: -20 },
  { label: "join", type: "method", detail: "(sep?) => string", apply: "join(", boost: -20 },
  { label: "push", type: "method", detail: "(...items) => number", apply: "push(", boost: -20 },
  { label: "pop", type: "method", detail: "()", apply: "pop()", boost: -20 },
  { label: "sort", type: "method", detail: "(compareFn?)", apply: "sort(", boost: -20 },
  { label: "reverse", type: "method", detail: "()", apply: "reverse()", boost: -20 },
  { label: "flat", type: "method", detail: "(depth?)", apply: "flat(", boost: -20 },
  { label: "at", type: "method", detail: "(index)", apply: "at(", boost: -20 },
  { label: "trim", type: "method", detail: "() => string", apply: "trim()", boost: -20 },
  { label: "split", type: "method", detail: "(sep) => string[]", apply: "split(", boost: -20 },
  { label: "replace", type: "method", detail: "(search, replace) => string", apply: "replace(", boost: -20 },
  { label: "replaceAll", type: "method", detail: "(search, replace) => string", apply: "replaceAll(", boost: -20 },
  { label: "startsWith", type: "method", detail: "(str) => boolean", apply: "startsWith(", boost: -20 },
  { label: "endsWith", type: "method", detail: "(str) => boolean", apply: "endsWith(", boost: -20 },
  { label: "toLowerCase", type: "method", detail: "() => string", apply: "toLowerCase()", boost: -20 },
  { label: "toUpperCase", type: "method", detail: "() => string", apply: "toUpperCase()", boost: -20 },
  { label: "substring", type: "method", detail: "(start, end?) => string", apply: "substring(", boost: -20 },
  { label: "padStart", type: "method", detail: "(len, fill?) => string", apply: "padStart(", boost: -20 },
  { label: "toFixed", type: "method", detail: "(digits?) => string", apply: "toFixed(", boost: -20 },
  { label: "toString", type: "method", detail: "() => string", apply: "toString()", boost: -20 },
];

const JS_RESERVED_NAMESPACES = new Set([
  "scene", "ease", "inputs", "frame", "transform", "style", "textStyle", "media", "path", "audio", "timing", "anim",
]);

function jsBuiltinsCompletionSource(context: CompletionContext): CompletionResult | null {
  const line = context.state.doc.lineAt(context.pos);
  const lineBefore = line.text.slice(0, context.pos - line.from);
  const dotMatch = lineBefore.match(/\b(Math|console|JSON|Object|Array|Number|String|Date|Promise|Reflect)\.([\w$]*)$/);
  if (dotMatch) {
    const [, ns, prefix] = dotMatch;
    const list = JS_MEMBER_MAP[ns];
    if (list) {
      return {
        from: context.pos - prefix.length,
        options: list,
        validFor: /^[\w$]*$/,
      };
    }
  }
  // Common JS prototype fallback for general variables / literals (e.g. arr., str., (1.23).)
  const anyDot = lineBefore.match(/([A-Za-z_$][\w$]*|\)|\]|["'`])\.([\w$]*)$/);
  if (anyDot) {
    const [, lhs, prefix] = anyDot;
    if (!JS_RESERVED_NAMESPACES.has(lhs) && !JS_MEMBER_MAP[lhs]) {
      return {
        from: context.pos - prefix.length,
        options: JS_COMMON_PROTOTYPE_MEMBERS,
        validFor: /^[\w$]*$/,
      };
    }
    return null;
  }
  const word = context.matchBefore(/[A-Za-z_$][\w$]*$/);
  if (!word && !context.explicit) return null;
  if (word && word.from === word.to && !context.explicit) return null;
  return {
    from: word ? word.from : context.pos,
    options: JS_STANDARD_GLOBALS,
    validFor: /^[\w$]*$/,
  };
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
      borderRadius: "0",
      overflow: "hidden",
    },
    "&.cm-focused": {
      outline: "none",
    },
    ".cm-scroller": {
      fontFamily: "inherit",
      lineHeight: "1.55",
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
  wordWrap = true,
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
  const wrapComp = useRef(new Compartment());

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
        wrapComp.current.of(wordWrap ? EditorView.lineWrapping : []),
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
                minHeight: "100%",
                alignItems: "stretch",
              },
              ".cm-gutters": {
                minHeight: "100%",
                alignSelf: "stretch",
              },
              ".cm-content": {
                minHeight: "100%",
              },
            })
          : EditorView.theme({
              "&": {
                border: "1px solid #202026",
                borderRadius: "0",
              },
              "&.cm-focused": {
                borderColor: "#3f3f46",
              },
              ".cm-scroller": {
                minHeight: `${minHeight}px`,
                maxHeight: "320px",
              },
            }),
        placeholderComp.current.of(cmPlaceholder(placeholder)),
        javascriptLanguage.data.of({
          autocomplete: buildCompletionSource(catalogRef, layersRef),
        }),
        javascriptLanguage.data.of({
          autocomplete: jsBuiltinsCompletionSource,
        }),
        javascriptLanguage.data.of({
          autocomplete: localCompletionSource,
        }),
        javascriptLanguage.data.of({
          autocomplete: completeFromList(jsSnippets),
        }),
        autocompletion({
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

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    view.dispatch({
      effects: wrapComp.current.reconfigure(wordWrap ? EditorView.lineWrapping : []),
    });
  }, [wordWrap]);

  return (
    <div
      ref={hostRef}
      className={`${fullHeight ? "h-full " : ""}w-full${className ? ` ${className}` : ""}`}
      aria-label="Scene Script Editor"
    />
  );
}
