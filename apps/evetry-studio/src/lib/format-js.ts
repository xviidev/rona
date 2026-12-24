/**
 * Lightweight JavaScript beautifier for the Scene Script editor.
 * Preserves strings, template literals, and line/block comments while
 * normalizing indentation (2 spaces), brace line breaks, and spacing.
 */
export function formatJavaScript(source: string): string {
  const trimmed = source.trim();
  if (!trimmed) return "";

  const lines: string[] = [];
  let current = "";
  let indent = 0;
  let parenDepth = 0;

  const pushLine = () => {
    const clean = current.trimEnd();
    if (clean.length > 0) {
      lines.push("  ".repeat(Math.max(0, indent)) + clean.trimStart());
    } else if (lines.length > 0 && lines[lines.length - 1] !== "") {
      lines.push("");
    }
    current = "";
  };

  const len = trimmed.length;
  let i = 0;

  while (i < len) {
    const ch = trimmed[i];
    const next = i + 1 < len ? trimmed[i + 1] : "";

    // Single-line comment
    if (ch === "/" && next === "/") {
      let end = trimmed.indexOf("\n", i);
      if (end === -1) end = len;
      const comment = trimmed.slice(i, end).trimEnd();
      if (current.trim().length > 0) {
        current = current.trimEnd() + " " + comment;
      } else {
        current = comment;
      }
      pushLine();
      i = end + 1;
      continue;
    }

    // Block comment
    if (ch === "/" && next === "*") {
      const end = trimmed.indexOf("*/", i + 2);
      const closeIdx = end === -1 ? len : end + 2;
      const comment = trimmed.slice(i, closeIdx);
      current += comment;
      i = closeIdx;
      continue;
    }

    // String or template literal
    if (ch === '"' || ch === "'" || ch === "`") {
      const quote = ch;
      let j = i + 1;
      while (j < len) {
        if (trimmed[j] === "\\") {
          j += 2;
          continue;
        }
        if (trimmed[j] === quote) {
          j += 1;
          break;
        }
        j += 1;
      }
      current += trimmed.slice(i, j);
      i = j;
      continue;
    }

    // Newline
    if (ch === "\r" || ch === "\n") {
      if (ch === "\r" && next === "\n") i += 1;
      if (current.trim().length > 0) {
        pushLine();
      } else if (lines.length > 0 && lines[lines.length - 1] !== "") {
        lines.push("");
      }
      i += 1;
      continue;
    }

    // Collapse multiple spaces/tabs inside a line
    if (ch === " " || ch === "\t") {
      if (current.length > 0 && !current.endsWith(" ") && !current.endsWith("(") && !current.endsWith("[")) {
        current += " ";
      }
      i += 1;
      continue;
    }

    if (ch === "(") {
      parenDepth += 1;
      current += ch;
      i += 1;
      continue;
    }

    if (ch === ")") {
      parenDepth = Math.max(0, parenDepth - 1);
      current = current.trimEnd() + ch;
      i += 1;
      continue;
    }

    if (ch === "{") {
      // Keep empty object `{}` inline
      let look = i + 1;
      while (look < len && (trimmed[look] === " " || trimmed[look] === "\t" || trimmed[look] === "\n" || trimmed[look] === "\r")) {
        look += 1;
      }
      if (look < len && trimmed[look] === "}") {
        if (current.length > 0 && !current.endsWith(" ") && !current.endsWith("(") && !current.endsWith("[") && !current.endsWith(":")) {
          current += " ";
        }
        current += "{}";
        i = look + 1;
        continue;
      }

      if (current.length > 0 && !current.endsWith(" ") && !current.endsWith("(") && !current.endsWith("[")) {
        current += " ";
      }
      current += "{";
      pushLine();
      indent += 1;
      i += 1;
      continue;
    }

    if (ch === "}") {
      if (current.trim().length > 0) {
        pushLine();
      }
      indent = Math.max(0, indent - 1);
      current = "}";

      // Check if followed by `;`, `,`, `)`, or `else`/`catch`/`finally`
      let look = i + 1;
      while (look < len && (trimmed[look] === " " || trimmed[look] === "\t")) {
        look += 1;
      }
      const nextCh = look < len ? trimmed[look] : "";
      if (nextCh === ";" || nextCh === "," || nextCh === ")") {
        current += nextCh;
        i = look + 1;
        if (nextCh !== ")") {
          pushLine();
        }
        continue;
      }
      const rest = trimmed.slice(look);
      if (/^(?:else|catch|finally)\b/.test(rest)) {
        current += " ";
        i = look;
        continue;
      }

      pushLine();
      i += 1;
      continue;
    }

    if (ch === ";" && parenDepth === 0) {
      current = current.trimEnd() + ";";
      pushLine();
      i += 1;
      continue;
    }

    if (ch === ",") {
      current = current.trimEnd() + ", ";
      i += 1;
      continue;
    }

    current += ch;
    i += 1;
  }

  if (current.trim().length > 0) {
    pushLine();
  }

  // Trim trailing blank lines
  while (lines.length > 0 && lines[lines.length - 1] === "") {
    lines.pop();
  }

  return lines.join("\n") + "\n";
}
