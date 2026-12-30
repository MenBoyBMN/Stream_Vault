import { useEffect, useRef } from "react";

interface EscapeEntry {
  id: symbol;
  handler: () => void;
}

const escapeStack: EscapeEntry[] = [];
let listenerAttached = false;

function handleGlobalEscape(e: KeyboardEvent): void {
  if (e.key !== "Escape") return;
  const top = escapeStack[escapeStack.length - 1];
  if (!top) return;
  e.preventDefault();
  e.stopPropagation();
  top.handler();
}

function ensureGlobalListener(): void {
  if (listenerAttached || typeof window === "undefined") return;
  window.addEventListener("keydown", handleGlobalEscape, true);
  listenerAttached = true;
}

/**
 * LIFO Escape-key stack so pressing Escape always closes only the topmost active modal/drawer.
 */
export function useEscapeKey(active: boolean, onEscape: () => void): void {
  const handlerRef = useRef(onEscape);

  useEffect(() => {
    handlerRef.current = onEscape;
  }, [onEscape]);

  useEffect(() => {
    if (!active) return;
    ensureGlobalListener();
    const id = Symbol("escape-entry");
    escapeStack.push({
      id,
      handler: () => handlerRef.current(),
    });
    return () => {
      const idx = escapeStack.findIndex((item) => item.id === id);
      if (idx >= 0) {
        escapeStack.splice(idx, 1);
      }
      if (escapeStack.length === 0 && listenerAttached && typeof window !== "undefined") {
        window.removeEventListener("keydown", handleGlobalEscape, true);
        listenerAttached = false;
      }
    };
  }, [active]);
}
