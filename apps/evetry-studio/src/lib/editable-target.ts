/**
 * Memeriksa apakah sebuah node DOM merupakan elemen input teks yang sedang diedit
 * (input, textarea, select, contentEditable, atau role="textbox").
 */
export function isEditableElement(node: EventTarget | Node | null | undefined): boolean {
  if (!node) return false;
  const el =
    node instanceof HTMLElement
      ? node
      : node instanceof Node
        ? node.parentElement
        : null;
  if (!el) return false;
  const tag = el.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") {
    return true;
  }
  if (el.isContentEditable) return true;
  if (el.closest('[contenteditable="true"], [contenteditable=""], [role="textbox"]')) {
    return true;
  }
  return false;
}

/**
 * Mengembalikan true jika target event atau `document.activeElement` berada di dalam
 * area pengetikan teks sehingga semua shortcut keyboard/paste global studio harus diabaikan.
 */
export function isEditableEvent(ev: Pick<Event, "target">): boolean {
  if (isEditableElement(ev.target)) return true;
  if (typeof document !== "undefined" && isEditableElement(document.activeElement)) {
    return true;
  }
  return false;
}
