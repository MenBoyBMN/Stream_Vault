import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export type DesignStyle = "glass" | "monochrome" | "anime" | "art";
export type ColorModePreference = "dark" | "light" | "system";
export type ResolvedColorMode = "dark" | "light";

export const STYLE_STORAGE_KEY = "streamvault.style";
export const COLOR_MODE_STORAGE_KEY = "streamvault.colorMode";
export const LEGACY_THEME_STORAGE_KEY = "streamvault.theme";
export const GLASS_ACCENT_STORAGE_KEY = "streamvault.glassAccent";
export const GLASS_BACKDROP_STORAGE_KEY = "streamvault.glassBackdrop";
export const GLASS_OPACITY_STORAGE_KEY = "streamvault.glassOpacity";

export const DEFAULT_GLASS_OPACITY = 65;
export const GLASS_OPACITY_MIN = 35;
export const GLASS_OPACITY_MAX = 90;
export const GLASS_SHELL_OPACITY_OFFSET = 22;

export interface GlassAccentPreset {
  id: string;
  label: string;
  darkHex: string;
  lightHex: string;
}

export const GLASS_ACCENT_PRESETS: GlassAccentPreset[] = [
  { id: "default", label: "Cobalt", darkHex: "#5294ff", lightHex: "#2563eb" },
  { id: "teal", label: "Ngọc bích", darkHex: "#2cc2b3", lightHex: "#0d9488" },
  { id: "emerald", label: "Lục bảo", darkHex: "#34c77b", lightHex: "#16a34a" },
  { id: "amber", label: "Hổ phách", darkHex: "#eea62b", lightHex: "#d97706" },
  { id: "rose", label: "Hồng san hô", darkHex: "#f45d7a", lightHex: "#e11d48" },
  { id: "iris", label: "Tím khói", darkHex: "#8f74ff", lightHex: "#7c3aed" },
  { id: "slate", label: "Bạc đá", darkHex: "#94a3b8", lightHex: "#475569" },
];

export interface StylePreviewPalette {
  bg: string;
  surface: string;
  border: string;
  accent: string;
  ink: string;
  shadow: string;
  radius: string;
  dotPattern?: string;
}

export interface DesignStyleOption {
  id: DesignStyle;
  name: string;
  subtitle: string;
  badge: string;
  preview: Record<ResolvedColorMode, StylePreviewPalette>;
}

export const DESIGN_STYLE_OPTIONS: DesignStyleOption[] = [
  {
    id: "glass",
    name: "Liquid Glass",
    subtitle: "Kính mờ nhiều lớp · Tùy chỉnh màu · Xuyên nền",
    badge: "Mặc định",
    preview: {
      dark: {
        bg: "#0b0d12",
        surface: "rgba(30, 34, 44, 0.78)",
        border: "rgba(255, 255, 255, 0.14)",
        accent: "#5294ff",
        ink: "#f5f6fa",
        shadow: "0 8px 18px -10px rgba(0, 0, 0, 0.65)",
        radius: "10px",
      },
      light: {
        bg: "#e6eaf2",
        surface: "rgba(255, 255, 255, 0.88)",
        border: "rgba(20, 28, 46, 0.12)",
        accent: "#2563eb",
        ink: "#14161b",
        shadow: "0 6px 14px -8px rgba(15, 23, 42, 0.16)",
        radius: "10px",
      },
    },
  },
  {
    id: "monochrome",
    name: "Monochrome",
    subtitle: "Trắng đen Thụy Sĩ · Góc sắc · Đường kẻ tinh giản",
    badge: "Tối giản",
    preview: {
      dark: {
        bg: "#0a0a0a",
        surface: "#151515",
        border: "rgba(255, 255, 255, 0.28)",
        accent: "#f5f5f5",
        ink: "#f5f5f5",
        shadow: "none",
        radius: "2px",
        dotPattern:
          "radial-gradient(rgba(255,255,255,0.12) 1px, transparent 1px)",
      },
      light: {
        bg: "#f2f2ef",
        surface: "#ffffff",
        border: "rgba(17, 17, 17, 0.28)",
        accent: "#111111",
        ink: "#111111",
        shadow: "none",
        radius: "2px",
        dotPattern:
          "radial-gradient(rgba(17,17,17,0.12) 1px, transparent 1px)",
      },
    },
  },
  {
    id: "anime",
    name: "Anime",
    subtitle: "Cel-Manga hiện đại · Viền mực · Bóng lệch xúc giác",
    badge: "Cel-Manga",
    preview: {
      dark: {
        bg: "#07080f",
        surface: "#1b2036",
        border: "#5d6cb0",
        accent: "#ff3868",
        ink: "#fbfcff",
        shadow: "3px 3px 0 #03040a, 4.5px 4.5px 0 #ff3868",
        radius: "6px",
        dotPattern:
          "radial-gradient(rgba(160,174,255,0.24) 1.2px, transparent 1.2px)",
      },
      light: {
        bg: "#f8f4eb",
        surface: "#ffffff",
        border: "#1a1b26",
        accent: "#ee2b57",
        ink: "#141520",
        shadow: "3px 3px 0 #1a1b26",
        radius: "6px",
        dotPattern:
          "radial-gradient(rgba(26,27,38,0.12) 1.2px, transparent 1.2px)",
      },
    },
  },
  {
    id: "art",
    name: "Cyberpop Arena",
    subtitle: "Esports · Cyberpop · Maximalism rực rỡ năng động",
    badge: "Esports",
    preview: {
      dark: {
        bg: "#090418",
        surface: "#1b123c",
        border: "#00f0ff",
        accent: "#c8ff00",
        ink: "#fdfbff",
        shadow: "3px 3px 0 #ff2291, 5px 5px 0 #00f0ff",
        radius: "3px 9px 3px 9px",
        dotPattern:
          "linear-gradient(rgba(0,240,255,0.16) 1px, transparent 1px), linear-gradient(90deg, rgba(255,34,145,0.16) 1px, transparent 1px)",
      },
      light: {
        bg: "#eae4ff",
        surface: "#ffffff",
        border: "#160933",
        accent: "#ff1487",
        ink: "#160933",
        shadow: "3px 3px 0 #7b2dff, 5px 5px 0 #d8ff29",
        radius: "3px 9px 3px 9px",
        dotPattern:
          "linear-gradient(rgba(123,45,255,0.14) 1px, transparent 1px), linear-gradient(90deg, rgba(255,20,135,0.14) 1px, transparent 1px)",
      },
    },
  },
];

export const COLOR_MODE_OPTIONS: {
  id: ColorModePreference;
  label: string;
}[] = [
  { id: "dark", label: "Tối" },
  { id: "light", label: "Sáng" },
  { id: "system", label: "Theo Windows" },
];

const GLASS_INLINE_ACCENT_VARS = [
  "--sv-accent",
  "--sv-accent-2",
  "--sv-accent-soft",
  "--sv-accent-line",
  "--sv-accent-glow",
  "--sv-ink-inv",
  "--sv-mesh-1",
] as const;

export function isValidDesignStyle(value: unknown): value is DesignStyle {
  return (
    value === "glass" ||
    value === "monochrome" ||
    value === "anime" ||
    value === "art"
  );
}

export function isValidColorModePreference(
  value: unknown
): value is ColorModePreference {
  return value === "dark" || value === "light" || value === "system";
}

export function parseStoredGlassBlur(value: string | null): boolean {
  if (!value) return false;
  return (
    value === "on" ||
    value === "true" ||
    value === "acrylic" ||
    value === "blur" ||
    value === "mica"
  );
}

export function isValidHexColor(value: string): boolean {
  return /^#[0-9a-fA-F]{6}$/.test(value.trim());
}

export function parseHexRgb(hex: string): [number, number, number] | null {
  const clean = hex.trim();
  if (!isValidHexColor(clean)) return null;
  const r = parseInt(clean.slice(1, 3), 16);
  const g = parseInt(clean.slice(3, 5), 16);
  const b = parseInt(clean.slice(5, 7), 16);
  return [r, g, b];
}

function rgbToHex(r: number, g: number, b: number): string {
  const clamp = (n: number) => Math.max(0, Math.min(255, Math.round(n)));
  return (
    "#" +
    [clamp(r), clamp(g), clamp(b)]
      .map((n) => n.toString(16).padStart(2, "0"))
      .join("")
  );
}

export function darkenHex(hex: string, factor = 0.84): string {
  const rgb = parseHexRgb(hex);
  if (!rgb) return hex;
  return rgbToHex(rgb[0] * factor, rgb[1] * factor, rgb[2] * factor);
}

export function contrastInkForHex(hex: string): string {
  const rgb = parseHexRgb(hex);
  if (!rgb) return "#ffffff";
  const toLinear = (v: number) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
  };
  const lum =
    0.2126 * toLinear(rgb[0]) +
    0.7152 * toLinear(rgb[1]) +
    0.0722 * toLinear(rgb[2]);
  return lum > 0.48 ? "#0b0d12" : "#ffffff";
}

export function resolveGlassAccentHex(
  glassAccent: string,
  resolvedMode: ResolvedColorMode
): string | null {
  if (!glassAccent || glassAccent === "default") return null;
  const preset = GLASS_ACCENT_PRESETS.find((p) => p.id === glassAccent);
  if (preset) {
    return resolvedMode === "dark" ? preset.darkHex : preset.lightHex;
  }
  if (isValidHexColor(glassAccent)) {
    return glassAccent.trim().toLowerCase();
  }
  return null;
}

export function clampGlassOpacity(value: unknown): number {
  const n = Number(value);
  if (!Number.isFinite(n)) return DEFAULT_GLASS_OPACITY;
  return Math.max(GLASS_OPACITY_MIN, Math.min(GLASS_OPACITY_MAX, Math.round(n)));
}

export function computeGlassLayerAlphas(sidebarOpacityPct: number): {
  sidebarTarget: number;
  shellAlpha: number;
  sidebarLayerAlpha: number;
} {
  const clamped = clampGlassOpacity(sidebarOpacityPct);
  const sidebarTarget = clamped / 100;
  const shellAlpha = Math.max(
    0.12,
    (clamped - GLASS_SHELL_OPACITY_OFFSET) / 100
  );
  const sidebarLayerAlpha = Math.max(
    0,
    Math.min(1, (sidebarTarget - shellAlpha) / (1 - shellAlpha))
  );
  return {
    sidebarTarget,
    shellAlpha,
    sidebarLayerAlpha,
  };
}

export function getDesignStyleName(style: DesignStyle): string {
  return (
    DESIGN_STYLE_OPTIONS.find((opt) => opt.id === style)?.name ?? "Liquid Glass"
  );
}

export function getSystemPrefersDark(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return true;
  }
  return window.matchMedia("(prefers-color-scheme: dark)").matches;
}

export function resolveColorMode(
  pref: ColorModePreference,
  systemDark?: boolean
): ResolvedColorMode {
  if (pref === "light") return "light";
  if (pref === "dark") return "dark";
  const prefersDark = systemDark ?? getSystemPrefersDark();
  return prefersDark ? "dark" : "light";
}

function readLegacyMigration(): {
  style: DesignStyle;
  colorMode: ColorModePreference;
} | null {
  try {
    const legacy = window.localStorage.getItem(LEGACY_THEME_STORAGE_KEY);
    if (legacy === "acrylic") {
      return { style: "glass", colorMode: "light" };
    }
    if (legacy === "obsidian" || legacy === "nordic") {
      return { style: "glass", colorMode: "dark" };
    }
  } catch {
    // Ignore storage access restrictions
  }
  return null;
}

export function readStoredStyle(): DesignStyle {
  try {
    const raw = window.localStorage.getItem(STYLE_STORAGE_KEY);
    if (isValidDesignStyle(raw)) return raw;
  } catch {
    // Ignore storage access restrictions
  }
  return readLegacyMigration()?.style ?? "glass";
}

export function readStoredColorMode(): ColorModePreference {
  try {
    const raw = window.localStorage.getItem(COLOR_MODE_STORAGE_KEY);
    if (isValidColorModePreference(raw)) return raw;
  } catch {
    // Ignore storage access restrictions
  }
  return readLegacyMigration()?.colorMode ?? "dark";
}

export function readStoredGlassAccent(): string {
  try {
    const raw = window.localStorage.getItem(GLASS_ACCENT_STORAGE_KEY);
    if (
      raw &&
      (raw === "default" ||
        GLASS_ACCENT_PRESETS.some((p) => p.id === raw) ||
        isValidHexColor(raw))
    ) {
      return raw;
    }
  } catch {
    // Ignore storage access restrictions
  }
  return "default";
}

export function readStoredGlassBlur(): boolean {
  try {
    const raw = window.localStorage.getItem(GLASS_BACKDROP_STORAGE_KEY);
    return parseStoredGlassBlur(raw);
  } catch {
    // Ignore storage access restrictions
  }
  return false;
}

export function readStoredGlassOpacity(): number {
  try {
    const raw = window.localStorage.getItem(GLASS_OPACITY_STORAGE_KEY);
    if (raw !== null) return clampGlassOpacity(raw);
  } catch {
    // Ignore storage access restrictions
  }
  return DEFAULT_GLASS_OPACITY;
}

function syncNativeBackdrop(
  enabled: boolean,
  isDark: boolean,
  opacity: number
): void {
  if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) {
    return;
  }
  invoke("set_window_backdrop_effect", {
    enabled,
    isDark,
    opacity: clampGlassOpacity(opacity),
  }).catch(() => {
    // Ignore if unsupported platform or window unavailable
  });
}

export function applyThemeToDocument(
  style: DesignStyle,
  colorMode: ColorModePreference,
  systemDark?: boolean,
  glassAccent = "default",
  glassBlur = false,
  glassOpacity = DEFAULT_GLASS_OPACITY
): ResolvedColorMode {
  const resolved = resolveColorMode(colorMode, systemDark);
  const effectiveBlur = style === "glass" && glassBlur;
  const clampedOpacity = clampGlassOpacity(glassOpacity);

  if (typeof document !== "undefined") {
    const root = document.documentElement;
    root.dataset.style = style;
    root.dataset.mode = resolved;
    root.dataset.theme = `${style}-${resolved}`;
    root.dataset.backdrop = effectiveBlur ? "blur" : "none";
    root.classList.toggle("dark", resolved === "dark");
    root.style.colorScheme = resolved;
    const { sidebarTarget, shellAlpha, sidebarLayerAlpha } =
      computeGlassLayerAlphas(clampedOpacity);
    root.style.setProperty("--sv-glass-opacity", String(sidebarTarget));
    root.style.setProperty("--sv-glass-shell-opacity", shellAlpha.toFixed(4));
    root.style.setProperty(
      "--sv-glass-sidebar-layer-opacity",
      sidebarLayerAlpha.toFixed(4)
    );

    const accentHex =
      style === "glass" ? resolveGlassAccentHex(glassAccent, resolved) : null;
    const rgb = accentHex ? parseHexRgb(accentHex) : null;

    if (accentHex && rgb) {
      const [r, g, b] = rgb;
      const dark = resolved === "dark";
      root.style.setProperty("--sv-accent", accentHex);
      root.style.setProperty("--sv-accent-2", darkenHex(accentHex, dark ? 0.82 : 0.84));
      root.style.setProperty(
        "--sv-accent-soft",
        `rgba(${r}, ${g}, ${b}, ${dark ? 0.17 : 0.12})`
      );
      root.style.setProperty(
        "--sv-accent-line",
        `rgba(${r}, ${g}, ${b}, ${dark ? 0.44 : 0.36})`
      );
      root.style.setProperty(
        "--sv-accent-glow",
        `0 6px 20px -6px rgba(${r}, ${g}, ${b}, ${dark ? 0.52 : 0.40})`
      );
      root.style.setProperty("--sv-ink-inv", contrastInkForHex(accentHex));
      root.style.setProperty(
        "--sv-mesh-1",
        `rgba(${r}, ${g}, ${b}, ${dark ? 0.24 : 0.22})`
      );
    } else {
      for (const prop of GLASS_INLINE_ACCENT_VARS) {
        root.style.removeProperty(prop);
      }
    }
  }

  syncNativeBackdrop(effectiveBlur, resolved === "dark", clampedOpacity);
  return resolved;
}

/**
 * Call before React mounts to prevent flash of wrong style/mode (CSP-safe, no inline script).
 */
export function initThemeSync(): {
  style: DesignStyle;
  colorMode: ColorModePreference;
  resolvedMode: ResolvedColorMode;
  glassAccent: string;
  glassBlur: boolean;
  glassOpacity: number;
} {
  const style = readStoredStyle();
  const colorMode = readStoredColorMode();
  const glassAccent = readStoredGlassAccent();
  const glassBlur = readStoredGlassBlur();
  const glassOpacity = readStoredGlassOpacity();
  const resolvedMode = applyThemeToDocument(
    style,
    colorMode,
    undefined,
    glassAccent,
    glassBlur,
    glassOpacity
  );
  return {
    style,
    colorMode,
    resolvedMode,
    glassAccent,
    glassBlur,
    glassOpacity,
  };
}

export function useTheme() {
  const [style, setStyleState] = useState<DesignStyle>(() => readStoredStyle());
  const [colorMode, setColorModeState] = useState<ColorModePreference>(() =>
    readStoredColorMode()
  );
  const [glassAccent, setGlassAccentState] = useState<string>(() =>
    readStoredGlassAccent()
  );
  const [glassBlur, setGlassBlurState] = useState<boolean>(() =>
    readStoredGlassBlur()
  );
  const [glassOpacity, setGlassOpacityState] = useState<number>(() =>
    readStoredGlassOpacity()
  );
  const [systemDark, setSystemDark] = useState<boolean>(() =>
    getSystemPrefersDark()
  );

  const resolvedMode = resolveColorMode(colorMode, systemDark);

  useEffect(() => {
    applyThemeToDocument(
      style,
      colorMode,
      systemDark,
      glassAccent,
      glassBlur,
      glassOpacity
    );
  }, [style, colorMode, systemDark, glassAccent, glassBlur, glassOpacity]);

  useEffect(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
      return;
    }
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = (e: MediaQueryListEvent) => setSystemDark(e.matches);
    setSystemDark(mq.matches);
    if (typeof mq.addEventListener === "function") {
      mq.addEventListener("change", onChange);
      return () => mq.removeEventListener("change", onChange);
    }
    return undefined;
  }, []);

  useEffect(() => {
    const onStorage = (e: StorageEvent) => {
      if (e.key === STYLE_STORAGE_KEY && isValidDesignStyle(e.newValue)) {
        setStyleState(e.newValue);
      } else if (
        e.key === COLOR_MODE_STORAGE_KEY &&
        isValidColorModePreference(e.newValue)
      ) {
        setColorModeState(e.newValue);
      } else if (e.key === GLASS_ACCENT_STORAGE_KEY && e.newValue) {
        setGlassAccentState(e.newValue);
      } else if (e.key === GLASS_BACKDROP_STORAGE_KEY) {
        setGlassBlurState(parseStoredGlassBlur(e.newValue));
      } else if (e.key === GLASS_OPACITY_STORAGE_KEY && e.newValue !== null) {
        setGlassOpacityState(clampGlassOpacity(e.newValue));
      }
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);

  const setStyle = useCallback((next: DesignStyle) => {
    setStyleState(next);
    try {
      window.localStorage.setItem(STYLE_STORAGE_KEY, next);
    } catch {
      // Ignore storage access restrictions
    }
  }, []);

  const setColorMode = useCallback((next: ColorModePreference) => {
    setColorModeState(next);
    try {
      window.localStorage.setItem(COLOR_MODE_STORAGE_KEY, next);
    } catch {
      // Ignore storage access restrictions
    }
  }, []);

  const setGlassAccent = useCallback((next: string) => {
    const normalized =
      next === "default" || GLASS_ACCENT_PRESETS.some((p) => p.id === next)
        ? next
        : isValidHexColor(next)
        ? next.trim().toLowerCase()
        : "default";
    setGlassAccentState(normalized);
    try {
      window.localStorage.setItem(GLASS_ACCENT_STORAGE_KEY, normalized);
    } catch {
      // Ignore storage access restrictions
    }
  }, []);

  const setGlassBlur = useCallback((enabled: boolean) => {
    setGlassBlurState(enabled);
    try {
      window.localStorage.setItem(
        GLASS_BACKDROP_STORAGE_KEY,
        enabled ? "on" : "off"
      );
    } catch {
      // Ignore storage access restrictions
    }
  }, []);

  const setGlassOpacity = useCallback((next: number) => {
    const clamped = clampGlassOpacity(next);
    setGlassOpacityState(clamped);
    try {
      window.localStorage.setItem(GLASS_OPACITY_STORAGE_KEY, String(clamped));
    } catch {
      // Ignore storage access restrictions
    }
  }, []);

  const toggleLightDark = useCallback(() => {
    const next: ResolvedColorMode = resolvedMode === "dark" ? "light" : "dark";
    setColorMode(next);
  }, [resolvedMode, setColorMode]);

  return {
    style,
    colorMode,
    resolvedMode,
    isDark: resolvedMode === "dark",
    glassAccent,
    glassBlur,
    glassOpacity,
    setStyle,
    setColorMode,
    setGlassAccent,
    setGlassBlur,
    setGlassOpacity,
    toggleLightDark,
  };
}
