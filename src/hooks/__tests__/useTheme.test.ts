import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  COLOR_MODE_STORAGE_KEY,
  GLASS_ACCENT_STORAGE_KEY,
  GLASS_BACKDROP_STORAGE_KEY,
  GLASS_OPACITY_STORAGE_KEY,
  LEGACY_THEME_STORAGE_KEY,
  STYLE_STORAGE_KEY,
  applyThemeToDocument,
  computeGlassLayerAlphas,
  contrastInkForHex,
  initThemeSync,
  useTheme,
} from "../useTheme";

describe("useTheme (2-axis DesignStyle × ColorMode + Liquid Glass customization)", () => {
  beforeEach(() => {
    window.localStorage.clear();
    document.documentElement.removeAttribute("data-style");
    document.documentElement.removeAttribute("data-mode");
    document.documentElement.removeAttribute("data-theme");
    document.documentElement.removeAttribute("data-backdrop");
    document.documentElement.classList.remove("dark");
    document.documentElement.removeAttribute("style");
    vi.restoreAllMocks();
  });

  it("defaults to glass + dark and sets data-style / data-mode / data-backdrop attributes", () => {
    const initial = initThemeSync();
    expect(initial).toEqual({
      style: "glass",
      colorMode: "dark",
      resolvedMode: "dark",
      glassAccent: "default",
      glassBlur: false,
      glassOpacity: 82,
    });
    expect(document.documentElement.dataset.style).toBe("glass");
    expect(document.documentElement.dataset.mode).toBe("dark");
    expect(document.documentElement.dataset.theme).toBe("glass-dark");
    expect(document.documentElement.dataset.backdrop).toBe("none");
    expect(document.documentElement.classList.contains("dark")).toBe(true);
  });

  it("keeps the selected design style untouched when toggling Light/Dark", () => {
    const { result } = renderHook(() => useTheme());

    act(() => {
      result.current.setStyle("anime");
    });
    expect(result.current.style).toBe("anime");
    expect(result.current.resolvedMode).toBe("dark");
    expect(window.localStorage.getItem(STYLE_STORAGE_KEY)).toBe("anime");

    act(() => {
      result.current.toggleLightDark();
    });
    expect(result.current.style).toBe("anime");
    expect(result.current.colorMode).toBe("light");
    expect(result.current.resolvedMode).toBe("light");
    expect(result.current.isDark).toBe(false);
    expect(document.documentElement.dataset.style).toBe("anime");
    expect(document.documentElement.dataset.mode).toBe("light");
    expect(document.documentElement.classList.contains("dark")).toBe(false);
    expect(window.localStorage.getItem(COLOR_MODE_STORAGE_KEY)).toBe("light");

    act(() => {
      result.current.toggleLightDark();
    });
    expect(result.current.style).toBe("anime");
    expect(result.current.resolvedMode).toBe("dark");
  });

  it("preserves active colorMode when switching between all 4 styles", () => {
    const { result } = renderHook(() => useTheme());

    act(() => {
      result.current.setColorMode("light");
    });

    for (const style of ["monochrome", "art", "glass", "anime"] as const) {
      act(() => {
        result.current.setStyle(style);
      });
      expect(result.current.style).toBe(style);
      expect(result.current.colorMode).toBe("light");
      expect(result.current.resolvedMode).toBe("light");
      expect(document.documentElement.dataset.style).toBe(style);
      expect(document.documentElement.dataset.mode).toBe("light");
    }
  });

  it("applies custom accent & blur only on glass style and cleans up on other styles", () => {
    const { result } = renderHook(() => useTheme());

    act(() => {
      result.current.setGlassAccent("#ffaa00");
      result.current.setGlassBlur(true);
      result.current.setGlassOpacity(64);
    });

    expect(window.localStorage.getItem(GLASS_ACCENT_STORAGE_KEY)).toBe("#ffaa00");
    expect(window.localStorage.getItem(GLASS_BACKDROP_STORAGE_KEY)).toBe("on");
    expect(window.localStorage.getItem(GLASS_OPACITY_STORAGE_KEY)).toBe("64");
    expect(document.documentElement.style.getPropertyValue("--sv-accent")).toBe("#ffaa00");
    expect(document.documentElement.style.getPropertyValue("--sv-ink-inv")).toBe("#0b0d12");
    expect(document.documentElement.dataset.backdrop).toBe("blur");
    expect(document.documentElement.style.getPropertyValue("--sv-glass-opacity")).toBe("0.64");
    expect(document.documentElement.style.getPropertyValue("--sv-glass-shell-opacity")).toBe("0.5000");
    const layerAlpha = Number(
      document.documentElement.style.getPropertyValue("--sv-glass-sidebar-layer-opacity")
    );
    const shellAlpha = Number(
      document.documentElement.style.getPropertyValue("--sv-glass-shell-opacity")
    );
    expect(shellAlpha + layerAlpha * (1 - shellAlpha)).toBeCloseTo(0.64, 4);

    // Switching away from glass cleans up inline accent & resets data-backdrop to none
    act(() => {
      result.current.setStyle("monochrome");
    });
    expect(document.documentElement.style.getPropertyValue("--sv-accent")).toBe("");
    expect(document.documentElement.dataset.backdrop).toBe("none");

    // Switching back to glass restores user customization
    act(() => {
      result.current.setStyle("glass");
    });
    expect(document.documentElement.style.getPropertyValue("--sv-accent")).toBe("#ffaa00");
    expect(document.documentElement.dataset.backdrop).toBe("blur");

    // Clamps opacity to 50..96
    act(() => {
      result.current.setGlassOpacity(5);
    });
    expect(result.current.glassOpacity).toBe(50);
    act(() => {
      result.current.setGlassOpacity(99);
    });
    expect(result.current.glassOpacity).toBe(96);

    // Direct helper check at default 82%
    const alphas = computeGlassLayerAlphas(82);
    expect(alphas.sidebarTarget).toBeCloseTo(0.82, 4);
    expect(alphas.shellAlpha).toBeCloseTo(0.68, 4);
    expect(
      alphas.shellAlpha + alphas.sidebarLayerAlpha * (1 - alphas.shellAlpha)
    ).toBeCloseTo(0.82, 4);
  });

  it("computes accessible contrast ink and migrates legacy theme & backdrop keys", () => {
    expect(contrastInkForHex("#ffdd33")).toBe("#0b0d12");
    expect(contrastInkForHex("#1d4ed8")).toBe("#ffffff");

    window.localStorage.setItem(LEGACY_THEME_STORAGE_KEY, "acrylic");
    for (const legacyBackdrop of ["acrylic", "mica", "blur"] as const) {
      window.localStorage.setItem(GLASS_BACKDROP_STORAGE_KEY, legacyBackdrop);
      const migrated = initThemeSync();
      expect(migrated.style).toBe("glass");
      expect(migrated.colorMode).toBe("light");
      expect(migrated.glassBlur).toBe(true);
    }

    window.localStorage.setItem(GLASS_BACKDROP_STORAGE_KEY, "none");
    expect(initThemeSync().glassBlur).toBe(false);

    expect(applyThemeToDocument("art", "system", false)).toBe("light");
    expect(document.documentElement.dataset.style).toBe("art");
    expect(document.documentElement.style.colorScheme).toBe("light");
  });
});
