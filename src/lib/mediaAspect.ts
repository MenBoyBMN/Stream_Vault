export const DEFAULT_MEDIA_ASPECT = "16 / 9";
export const MIN_MEDIA_ASPECT_RATIO = 9 / 21;
export const MAX_MEDIA_ASPECT_RATIO = 21 / 9;

export function formatMediaAspect(width: number, height: number): string {
  if (
    !Number.isFinite(width) ||
    !Number.isFinite(height) ||
    width <= 0 ||
    height <= 0
  ) {
    return DEFAULT_MEDIA_ASPECT;
  }

  const ratio = width / height;
  if (ratio < MIN_MEDIA_ASPECT_RATIO) {
    return "9 / 21";
  }
  if (ratio > MAX_MEDIA_ASPECT_RATIO) {
    return "21 / 9";
  }

  if (Number.isInteger(width) && Number.isInteger(height)) {
    return `${width} / ${height}`;
  }
  return `${Number(ratio.toFixed(4))}`;
}

export function parseResolutionAspect(
  resolution?: string | null
): string | null {
  if (!resolution) return null;
  const match = resolution.match(/(\d{2,5})\s*[x×]\s*(\d{2,5})/i);
  if (!match) return null;
  const width = Number(match[1]);
  const height = Number(match[2]);
  if (!Number.isFinite(width) || !Number.isFinite(height) || width <= 0 || height <= 0) {
    return null;
  }
  return formatMediaAspect(width, height);
}

export function aspectRatioNumber(aspect: string): number {
  const parts = aspect.split("/").map((p) => Number(p.trim()));
  if (
    parts.length === 2 &&
    Number.isFinite(parts[0]) &&
    Number.isFinite(parts[1]) &&
    parts[0] > 0 &&
    parts[1] > 0
  ) {
    return Number((parts[0] / parts[1]).toFixed(4));
  }
  const single = Number(aspect);
  if (Number.isFinite(single) && single > 0) {
    return Number(single.toFixed(4));
  }
  return 16 / 9;
}

