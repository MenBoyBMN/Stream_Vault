import { useCallback, useEffect, useMemo, useState } from "react";
import type { DateGroup } from "../lib/dateGroups";

function readSessionOverrides(storageKey: string): Record<string, boolean> {
  try {
    const raw = window.sessionStorage.getItem(storageKey);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return {};
    }
    const clean: Record<string, boolean> = {};
    for (const [k, v] of Object.entries(parsed)) {
      if (typeof v === "boolean") {
        clean[k] = v;
      }
    }
    return clean;
  } catch {
    return {};
  }
}

function writeSessionOverrides(
  storageKey: string,
  overrides: Record<string, boolean>
): void {
  try {
    window.sessionStorage.setItem(storageKey, JSON.stringify(overrides));
  } catch {
    // Ignore storage quota or private-mode restrictions
  }
}

interface UseDateGroupCollapseOptions<T> {
  storageKey: string;
  groups: DateGroup<T>[];
  defaultExpandedKey: string | null;
  isFiltering: boolean;
  filterSignature: string;
}

/**
 * Manages collapsible state for date-grouped lists with:
 * - Default newest day expanded, older days collapsed
 * - Session-scoped persistence via sessionStorage
 * - Temporary auto-expansion of matching groups while filtering/searching
 */
export function useDateGroupCollapse<T>({
  storageKey,
  groups,
  defaultExpandedKey,
  isFiltering,
  filterSignature,
}: UseDateGroupCollapseOptions<T>) {
  const [sessionOverrides, setSessionOverrides] = useState<
    Record<string, boolean>
  >(() => readSessionOverrides(storageKey));

  const [filterOverrides, setFilterOverrides] = useState<
    Record<string, boolean>
  >({});

  // Reset temporary per-filter overrides whenever the active filter changes or clears
  useEffect(() => {
    setFilterOverrides({});
  }, [isFiltering, filterSignature]);

  useEffect(() => {
    writeSessionOverrides(storageKey, sessionOverrides);
  }, [storageKey, sessionOverrides]);

  const isExpanded = useCallback(
    (key: string): boolean => {
      if (isFiltering) {
        if (key in filterOverrides) {
          return filterOverrides[key];
        }
        return true;
      }
      if (key in sessionOverrides) {
        return sessionOverrides[key];
      }
      return defaultExpandedKey !== null && key === defaultExpandedKey;
    },
    [isFiltering, filterOverrides, sessionOverrides, defaultExpandedKey]
  );

  const toggleGroup = useCallback(
    (key: string) => {
      const next = !isExpanded(key);
      if (isFiltering) {
        setFilterOverrides((prev) => ({ ...prev, [key]: next }));
      } else {
        setSessionOverrides((prev) => ({ ...prev, [key]: next }));
      }
    },
    [isExpanded, isFiltering]
  );

  const allExpanded = useMemo(
    () => groups.length > 0 && groups.every((g) => isExpanded(g.key)),
    [groups, isExpanded]
  );

  const toggleAll = useCallback(() => {
    const nextValue = !allExpanded;
    const patch: Record<string, boolean> = {};
    for (const group of groups) {
      patch[group.key] = nextValue;
    }
    if (isFiltering) {
      setFilterOverrides((prev) => ({ ...prev, ...patch }));
    } else {
      setSessionOverrides((prev) => ({ ...prev, ...patch }));
    }
  }, [allExpanded, groups, isFiltering]);

  return {
    isExpanded,
    toggleGroup,
    allExpanded,
    toggleAll,
  };
}
