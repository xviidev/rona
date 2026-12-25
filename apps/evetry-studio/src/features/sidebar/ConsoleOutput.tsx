import { useState, type ReactNode } from "react";
import { ArrowDown01Icon, ArrowRight01Icon } from "@hugeicons/core-free-icons";
import { HugeiconsIcon } from "@hugeicons/react";

interface RonaConsoleNode {
  __rona_node: true;
  id: string;
  name: string;
  type: string;
  role?: string;
  visible?: boolean;
  text?: string;
  frame?: Record<string, unknown>;
  transform?: Record<string, unknown>;
  style?: Record<string, unknown>;
  textStyle?: Record<string, unknown>;
  media?: Record<string, unknown>;
  path?: Record<string, unknown>;
  effect?: Record<string, unknown>;
  effects?: unknown[];
  timing?: Record<string, unknown>;
  audio?: Record<string, unknown>;
  anim?: Record<string, unknown>;
  data?: Record<string, unknown>;
  children?: RonaConsoleNode[];
  childCount?: number;
  [key: string]: unknown;
}

const CANONICAL_NODE_KEYS = [
  "id",
  "name",
  "type",
  "role",
  "visible",
  "text",
  "frame",
  "transform",
  "style",
  "textStyle",
  "media",
  "path",
  "effect",
  "effects",
  "timing",
  "audio",
  "anim",
  "data",
  "children",
  "childCount",
];

function isRonaConsoleNode(val: unknown): val is RonaConsoleNode {
  return (
    typeof val === "object" &&
    val !== null &&
    (val as Record<string, unknown>).__rona_node === true &&
    typeof (val as Record<string, unknown>).type === "string"
  );
}

function isExpandable(val: unknown): boolean {
  if (val === null || typeof val !== "object") return false;
  if (Array.isArray(val)) return val.length > 0;
  return Object.keys(val as Record<string, unknown>).length > 0;
}

function getOrderedEntries(val: unknown): Array<[string, unknown]> {
  if (Array.isArray(val)) {
    return val.map((item, i) => [String(i), item]);
  }
  if (typeof val !== "object" || val === null) return [];
  const obj = val as Record<string, unknown>;
  if (isRonaConsoleNode(val)) {
    const seen = new Set<string>(["__rona_node"]);
    const out: Array<[string, unknown]> = [];
    for (const k of CANONICAL_NODE_KEYS) {
      if (k in obj && obj[k] !== undefined) {
        out.push([k, obj[k]]);
        seen.add(k);
      }
    }
    for (const [k, v] of Object.entries(obj)) {
      if (!seen.has(k) && v !== undefined) {
        out.push([k, v]);
      }
    }
    return out;
  }
  return Object.entries(obj).filter(([, v]) => v !== undefined);
}

function parseConsoleLine(
  line: string
): Array<{ kind: "text"; text: string } | { kind: "json"; value: unknown }> {
  const trimmed = line.trim();
  if (
    (trimmed.startsWith("{") && trimmed.endsWith("}")) ||
    (trimmed.startsWith("[") && trimmed.endsWith("]"))
  ) {
    try {
      return [{ kind: "json", value: JSON.parse(trimmed) }];
    } catch {
      // Fall through to mixed-token scanner
    }
  }

  const parts: Array<{ kind: "text"; text: string } | { kind: "json"; value: unknown }> = [];
  let cursor = 0;
  let textStart = 0;

  while (cursor < line.length) {
    const ch = line[cursor];
    if (ch === "{" || ch === "[") {
      const open = ch;
      const close = ch === "{" ? "}" : "]";
      let depth = 0;
      let inStr = false;
      let esc = false;
      let end = -1;

      for (let j = cursor; j < line.length; j += 1) {
        const c = line[j];
        if (inStr) {
          if (esc) {
            esc = false;
          } else if (c === "\\") {
            esc = true;
          } else if (c === '"') {
            inStr = false;
          }
          continue;
        }
        if (c === '"') {
          inStr = true;
        } else if (c === open) {
          depth += 1;
        } else if (c === close) {
          depth -= 1;
          if (depth === 0) {
            end = j;
            break;
          }
        }
      }

      if (end !== -1) {
        const candidate = line.slice(cursor, end + 1);
        try {
          const parsed = JSON.parse(candidate);
          if (cursor > textStart) {
            parts.push({ kind: "text", text: line.slice(textStart, cursor) });
          }
          parts.push({ kind: "json", value: parsed });
          cursor = end + 1;
          textStart = cursor;
          continue;
        } catch {
          // Not valid JSON; treat as plain text
        }
      }
    }
    cursor += 1;
  }

  if (textStart < line.length) {
    parts.push({ kind: "text", text: line.slice(textStart) });
  }

  return parts.length > 0 ? parts : [{ kind: "text", text: line }];
}

function highlightPlainText(text: string): ReactNode[] {
  const tokenRe =
    /("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|\b(?:true|false|null|undefined|NaN|Infinity)\b|\b[A-Za-z_$][\w$]*(?=\s*:)|-?\b\d+(?:\.\d+)?(?:px|s|ms|%|deg)?\b|#[0-9a-fA-F]{3,8}\b)/g;

  const nodes: ReactNode[] = [];
  let last = 0;
  let m: RegExpExecArray | null;
  let k = 0;

  while ((m = tokenRe.exec(text)) !== null) {
    if (m.index > last) {
      nodes.push(<span key={k++}>{text.slice(last, m.index)}</span>);
    }
    const tok = m[0];
    let cls = "text-[#e4e4e7]";
    if (tok.startsWith('"') || tok.startsWith("'")) {
      cls = "text-[#86efac]";
    } else if (tok === "true" || tok === "false") {
      cls = "text-[#f472b6]";
    } else if (tok === "null" || tok === "undefined" || tok === "NaN" || tok === "Infinity") {
      cls = "text-[#a1a1aa] italic";
    } else if (tok.startsWith("#")) {
      cls = "text-[#fbbf24]";
    } else if (/^-?\d/.test(tok)) {
      cls = "text-[#fdba74]";
    } else {
      cls = "text-[#c4b5fd]";
    }
    nodes.push(
      <span key={k++} className={cls}>
        {tok}
      </span>
    );
    last = m.index + tok.length;
  }

  if (last < text.length) {
    nodes.push(<span key={k++}>{text.slice(last)}</span>);
  }
  return nodes;
}

function PrimitiveToken({ value, compact = false }: { value: unknown; compact?: boolean }) {
  if (value === null) return <span className="italic text-[#71717a]">null</span>;
  if (value === undefined) return <span className="italic text-[#71717a]">undefined</span>;
  if (typeof value === "boolean") {
    return <span className="text-[#f472b6]">{String(value)}</span>;
  }
  if (typeof value === "number") {
    return <span className="text-[#fdba74]">{String(value)}</span>;
  }
  if (typeof value === "string") {
    const shown = compact && value.length > 22 ? `${value.slice(0, 22)}…` : value;
    return <span className="text-[#86efac]">{JSON.stringify(shown)}</span>;
  }
  if (Array.isArray(value)) {
    return <span className="text-[#a1a1aa]">Array({value.length})</span>;
  }
  if (isRonaConsoleNode(value)) {
    return (
      <span>
        <span className="italic text-[#93c5fd]">SceneNode</span>
        <span className="text-[#71717a]">(</span>
        <span className="text-[#7dd3fc]">{value.type}</span>
        <span className="text-[#71717a]">)</span>
      </span>
    );
  }
  return <span className="text-[#71717a]">{"{…}"}</span>;
}

function CollapsedPreview({ value }: { value: unknown }) {
  if (isRonaConsoleNode(value)) {
    const previewText =
      value.text && value.text.length > 16 ? `${value.text.slice(0, 16)}…` : value.text;
    return (
      <span className="min-w-0 truncate">
        <span className="italic text-[#93c5fd]">SceneNode</span>
        <span className="text-[#71717a]">(</span>
        <span className="text-[#7dd3fc]">{value.type}</span>
        <span className="text-[#71717a]">)</span>
        <span className="text-[#71717a]">{" { "}</span>
        {value.name && (
          <>
            <span className="text-[#a1a1aa]">name</span>
            <span className="text-[#71717a]">: </span>
            <span className="text-[#86efac]">{JSON.stringify(value.name)}</span>
          </>
        )}
        {value.role && (
          <>
            <span className="text-[#71717a]">, </span>
            <span className="text-[#a1a1aa]">role</span>
            <span className="text-[#71717a]">: </span>
            <span className="text-[#86efac]">{JSON.stringify(value.role)}</span>
          </>
        )}
        {previewText && (
          <>
            <span className="text-[#71717a]">, </span>
            <span className="text-[#a1a1aa]">text</span>
            <span className="text-[#71717a]">: </span>
            <span className="text-[#86efac]">{JSON.stringify(previewText)}</span>
          </>
        )}
        <span className="text-[#71717a]">{" … }"}</span>
      </span>
    );
  }

  if (Array.isArray(value)) {
    if (value.length === 0) return <span className="text-[#71717a]">[]</span>;
    const preview = value.slice(0, 4);
    return (
      <span className="min-w-0 truncate">
        <span className="text-[#71717a]">({value.length}) [</span>
        {preview.map((item, i) => (
          <span key={i}>
            {i > 0 && <span className="text-[#71717a]">, </span>}
            <PrimitiveToken value={item} compact />
          </span>
        ))}
        {value.length > 4 && <span className="text-[#71717a]">, …</span>}
        <span className="text-[#71717a]">]</span>
      </span>
    );
  }

  if (typeof value === "object" && value !== null) {
    const entries = getOrderedEntries(value);
    if (entries.length === 0) return <span className="text-[#71717a]">{"{}"}</span>;
    const preview = entries.slice(0, 3);
    return (
      <span className="min-w-0 truncate">
        <span className="text-[#71717a]">{"{ "}</span>
        {preview.map(([k, v], i) => (
          <span key={k}>
            {i > 0 && <span className="text-[#71717a]">, </span>}
            <span className="text-[#a1a1aa]">{k}</span>
            <span className="text-[#71717a]">: </span>
            <PrimitiveToken value={v} compact />
          </span>
        ))}
        {entries.length > 3 && <span className="text-[#71717a]">, …</span>}
        <span className="text-[#71717a]">{" }"}</span>
      </span>
    );
  }

  return <PrimitiveToken value={value} />;
}

/**
 * Chrome DevTools-aligned property row:
 * - Caret is ALWAYS in the fixed left 14px column before the property key
 * - Primitive rows reserve the exact same 14px spacer so all keys align vertically
 * - Collapsed object/array previews stay strictly on 1 truncated line (never wrap braces)
 */
function ConsoleTreeRow({
  propKey,
  value,
  defaultExpanded = false,
}: {
  propKey?: string;
  value: unknown;
  defaultExpanded?: boolean;
}) {
  const [expanded, setExpanded] = useState(defaultExpanded);
  const expandable = isExpandable(value);

  if (!expandable) {
    return (
      <div className="flex min-w-0 items-baseline leading-[1.5]">
        {propKey !== undefined && <span className="w-3.5 shrink-0" />}
        {propKey !== undefined && (
          <>
            <span className="shrink-0 text-[#c4b5fd]">{propKey}</span>
            <span className="mr-1 shrink-0 text-[#71717a]">:</span>
          </>
        )}
        <span className="min-w-0 break-all">
          <PrimitiveToken value={value} />
        </span>
      </div>
    );
  }

  const entries = getOrderedEntries(value);
  const isNode = isRonaConsoleNode(value);

  return (
    <div className="min-w-0">
      <div
        role="button"
        tabIndex={0}
        onClick={() => setExpanded((e) => !e)}
        onKeyDown={(ev) => {
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            setExpanded((e) => !e);
          }
        }}
        className="flex min-w-0 cursor-pointer items-center whitespace-nowrap rounded-[3px] leading-[1.5] hover:bg-white/[0.04]"
      >
        <span className="inline-flex h-3.5 w-3.5 shrink-0 items-center justify-center text-[#71717a]">
          <HugeiconsIcon
            icon={expanded ? ArrowDown01Icon : ArrowRight01Icon}
            size={10}
            strokeWidth={2}
          />
        </span>
        {propKey !== undefined && (
          <>
            <span className="shrink-0 text-[#c4b5fd]">{propKey}</span>
            <span className="mr-1 shrink-0 text-[#71717a]">:</span>
          </>
        )}
        {expanded ? (
          isNode ? (
            <span className="truncate">
              <span className="italic text-[#93c5fd]">SceneNode</span>
              <span className="text-[#71717a]">(</span>
              <span className="text-[#7dd3fc]">{(value as RonaConsoleNode).type}</span>
              <span className="text-[#71717a]">)</span>
            </span>
          ) : Array.isArray(value) ? (
            <span className="text-[#71717a]">Array({value.length})</span>
          ) : (
            <span className="text-[#71717a]">Object</span>
          )
        ) : (
          <CollapsedPreview value={value} />
        )}
      </div>

      {expanded && (
        <div className="ml-1.5 border-l border-[#23232a] pl-2">
          {entries.map(([k, v]) => (
            <ConsoleTreeRow key={k} propKey={k} value={v} />
          ))}
        </div>
      )}
    </div>
  );
}

export function ConsoleLogRow({ line }: { line: string; index?: number }) {
  const parts = parseConsoleLine(line);
  return (
    <div className="select-text border-b border-[#19191f] pb-1 text-[#e4e4e7]">
      <div className="min-w-0 space-y-0.5 select-text">
        {parts.map((part, idx) =>
          part.kind === "json" ? (
            <ConsoleTreeRow key={idx} value={part.value} />
          ) : (
            <span key={idx} className="whitespace-pre-wrap break-words">
              {highlightPlainText(part.text)}
            </span>
          )
        )}
      </div>
    </div>
  );
}
