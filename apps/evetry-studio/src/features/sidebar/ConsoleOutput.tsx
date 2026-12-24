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
  x?: number;
  y?: number;
  width?: number;
  height?: number;
  z?: number;
  opacity?: number;
  text?: string;
  children?: RonaConsoleNode[];
  childCount?: number;
}

function isRonaConsoleNode(val: unknown): val is RonaConsoleNode {
  return (
    typeof val === "object" &&
    val !== null &&
    (val as Record<string, unknown>).__rona_node === true &&
    typeof (val as Record<string, unknown>).type === "string"
  );
}

/**
 * Splits a raw console log line into top-level tokens where embedded JSON
 * objects/arrays (like serialized SceneNodes or plain objects) are parsed
 * into structured values and surrounding text stays as plain segments.
 */
function parseConsoleLine(line: string): Array<{ kind: "text"; text: string } | { kind: "json"; value: unknown }> {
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
          // Not valid JSON; treat as regular text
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

/**
 * Syntax-highlights plain console text (keys, numbers, dimensions, booleans,
 * quoted strings, null/undefined) to match the editor's highlight palette.
 */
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
      cls = "text-[#fb923c]";
    } else {
      // Key followed by `:`
      cls = "text-[#93c5fd]";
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

/** Browser DevTools-style collapsible DOM element view for Rona SceneNodes. */
function ConsoleDomNode({ node, defaultExpanded = false }: { node: RonaConsoleNode; defaultExpanded?: boolean }) {
  const [expanded, setExpanded] = useState(defaultExpanded);
  const children = node.children ?? [];
  const hasChildren = children.length > 0 || (node.childCount ?? 0) > 0;
  const propsEntries: Array<[string, unknown]> = [];

  if (node.x !== undefined || node.y !== undefined) {
    propsEntries.push(["frame", { x: node.x ?? 0, y: node.y ?? 0, w: node.width ?? 0, h: node.height ?? 0, z: node.z ?? 0 }]);
  }
  if (node.opacity !== undefined) propsEntries.push(["opacity", node.opacity]);
  if (node.visible !== undefined) propsEntries.push(["visible", node.visible]);
  if (node.text) propsEntries.push(["text", node.text]);
  propsEntries.push(["id", node.id]);

  return (
    <div className="inline-block max-w-full align-top">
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
        className="inline-flex cursor-pointer items-center gap-0.5 rounded-[3px] px-0.5 hover:bg-white/[0.05]"
      >
        <span className="inline-flex h-3.5 w-3.5 shrink-0 items-center justify-center text-[#71717a]">
          <HugeiconsIcon
            icon={expanded ? ArrowDown01Icon : ArrowRight01Icon}
            size={10}
            strokeWidth={2}
          />
        </span>
        <span className="text-[#71717a]">&lt;</span>
        <span className="text-[#7dd3fc]">{node.type}</span>
        {node.name && (
          <>
            <span className="text-[#c4b5fd]"> name</span>
            <span className="text-[#71717a]">=</span>
            <span className="text-[#86efac]">"{node.name}"</span>
          </>
        )}
        {node.role && (
          <>
            <span className="text-[#c4b5fd]"> role</span>
            <span className="text-[#71717a]">=</span>
            <span className="text-[#86efac]">"{node.role}"</span>
          </>
        )}
        {!expanded && hasChildren ? (
          <>
            <span className="text-[#71717a]">&gt;…&lt;/</span>
            <span className="text-[#7dd3fc]">{node.type}</span>
            <span className="text-[#71717a]">&gt;</span>
          </>
        ) : !expanded && node.text ? (
          <>
            <span className="text-[#71717a]">&gt;</span>
            <span className="max-w-[140px] truncate text-[#e4e4e7]">
              {node.text.length > 24 ? `${node.text.slice(0, 24)}…` : node.text}
            </span>
            <span className="text-[#71717a]">&lt;/</span>
            <span className="text-[#7dd3fc]">{node.type}</span>
            <span className="text-[#71717a]">&gt;</span>
          </>
        ) : (
          <span className="text-[#71717a]">{expanded ? ">" : " />"}</span>
        )}
      </div>

      {expanded && (
        <div className="ml-3.5 border-l border-[#23232a] pl-2 pt-0.5">
          {propsEntries.map(([k, v]) => (
            <div key={k} className="leading-[1.45]">
              <span className="text-[#93c5fd]">{k}</span>
              <span className="text-[#71717a]">: </span>
              <ConsoleJsonValue value={v} />
            </div>
          ))}
          {children.map((child) => (
            <div key={child.id} className="leading-[1.45]">
              <ConsoleDomNode node={child} />
            </div>
          ))}
          {children.length === 0 && (node.childCount ?? 0) > 0 && (
            <div className="text-[#71717a] italic">… {node.childCount} children</div>
          )}
          <div className="text-[#71717a]">
            &lt;/<span className="text-[#7dd3fc]">{node.type}</span>&gt;
          </div>
        </div>
      )}
    </div>
  );
}

/** Browser DevTools-style syntax-highlighted & collapsible JSON value viewer. */
function ConsoleJsonValue({ value }: { value: unknown }) {
  const [expanded, setExpanded] = useState(false);

  if (value === null) {
    return <span className="text-[#a1a1aa] italic">null</span>;
  }
  if (typeof value === "boolean") {
    return <span className="text-[#f472b6]">{String(value)}</span>;
  }
  if (typeof value === "number") {
    return <span className="text-[#fb923c]">{value}</span>;
  }
  if (typeof value === "string") {
    if (value === "undefined") {
      return <span className="text-[#a1a1aa] italic">undefined</span>;
    }
    return <span className="text-[#86efac]">"{value}"</span>;
  }

  if (isRonaConsoleNode(value)) {
    return <ConsoleDomNode node={value} />;
  }

  if (Array.isArray(value)) {
    if (value.length === 0) {
      return <span className="text-[#a1a1aa]">[]</span>;
    }
    return (
      <div className="inline-block max-w-full align-top">
        <span
          role="button"
          tabIndex={0}
          onClick={() => setExpanded((e) => !e)}
          onKeyDown={(ev) => {
            if (ev.key === "Enter" || ev.key === " ") {
              ev.preventDefault();
              setExpanded((e) => !e);
            }
          }}
          className="inline-flex cursor-pointer items-center gap-0.5 rounded-[3px] px-0.5 hover:bg-white/[0.05]"
        >
          <span className="inline-flex h-3.5 w-3.5 shrink-0 items-center justify-center text-[#71717a]">
            <HugeiconsIcon
              icon={expanded ? ArrowDown01Icon : ArrowRight01Icon}
              size={10}
              strokeWidth={2}
            />
          </span>
          <span className="text-[#a1a1aa]">Array({value.length})</span>
          {!expanded && (
            <span className="text-[#71717a]"> [ … ]</span>
          )}
        </span>
        {expanded && (
          <div className="ml-3.5 border-l border-[#23232a] pl-2 pt-0.5">
            {value.map((item, idx) => (
              <div key={idx} className="leading-[1.45]">
                <span className="text-[#71717a]">{idx}: </span>
                <ConsoleJsonValue value={item} />
              </div>
            ))}
          </div>
        )}
      </div>
    );
  }

  if (typeof value === "object") {
    const entries = Object.entries(value as Record<string, unknown>);
    if (entries.length === 0) {
      return <span className="text-[#a1a1aa]">{"{}"}</span>;
    }
    const previewKeys = entries.slice(0, 3);
    return (
      <div className="inline-block max-w-full align-top">
        <span
          role="button"
          tabIndex={0}
          onClick={() => setExpanded((e) => !e)}
          onKeyDown={(ev) => {
            if (ev.key === "Enter" || ev.key === " ") {
              ev.preventDefault();
              setExpanded((e) => !e);
            }
          }}
          className="inline-flex cursor-pointer items-center gap-0.5 rounded-[3px] px-0.5 hover:bg-white/[0.05]"
        >
          <span className="inline-flex h-3.5 w-3.5 shrink-0 items-center justify-center text-[#71717a]">
            <HugeiconsIcon
              icon={expanded ? ArrowDown01Icon : ArrowRight01Icon}
              size={10}
              strokeWidth={2}
            />
          </span>
          <span className="text-[#71717a]">{"{"}</span>
          {!expanded && (
            <span className="text-[#a1a1aa]">
              {previewKeys.map(([k, v], i) => (
                <span key={k}>
                  {i > 0 ? ", " : " "}
                  <span className="text-[#93c5fd]">{k}</span>
                  <span className="text-[#71717a]">: </span>
                  <span className="text-[#d4d4d8]">
                    {typeof v === "object" && v !== null
                      ? Array.isArray(v)
                        ? `Array(${v.length})`
                        : "{…}"
                      : typeof v === "string"
                        ? `"${v.length > 14 ? `${v.slice(0, 14)}…` : v}"`
                        : String(v)}
                  </span>
                </span>
              ))}
              {entries.length > 3 ? ", …" : ""}
              {" "}
            </span>
          )}
          <span className="text-[#71717a]">{"}"}</span>
        </span>
        {expanded && (
          <div className="ml-3.5 border-l border-[#23232a] pl-2 pt-0.5">
            {entries.map(([k, v]) => (
              <div key={k} className="leading-[1.45]">
                <span className="text-[#93c5fd]">{k}</span>
                <span className="text-[#71717a]">: </span>
                <ConsoleJsonValue value={v} />
              </div>
            ))}
          </div>
        )}
      </div>
    );
  }

  return <span className="text-[#e4e4e7]">{String(value)}</span>;
}

export function ConsoleLogRow({ line, index }: { line: string; index: number }) {
  const parts = parseConsoleLine(line);
  return (
    <div className="flex items-start gap-2 border-b border-[#19191f] pb-1 text-[#e4e4e7]">
      <span className="w-5 shrink-0 select-none text-right text-[#52525b]">
        {index + 1}
      </span>
      <div className="min-w-0 flex-1 break-words whitespace-pre-wrap">
        {parts.map((part, idx) =>
          part.kind === "json" ? (
            <ConsoleJsonValue key={idx} value={part.value} />
          ) : (
            <span key={idx}>{highlightPlainText(part.text)}</span>
          )
        )}
      </div>
    </div>
  );
}
