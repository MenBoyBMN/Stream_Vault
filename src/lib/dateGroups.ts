export interface DateGroup<T> {
  key: string;
  label: string;
  items: T[];
}

const UNKNOWN_DATE_KEY = "unknown";
const UNKNOWN_DATE_LABEL = "Không rõ ngày";

function pad2(value: number): string {
  return value.toString().padStart(2, "0");
}

function localDayStartMs(date: Date): number {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
}

function formatDayInfo(
  date: Date,
  now: Date
): { key: string; label: string } {
  const year = date.getFullYear();
  const month = date.getMonth() + 1;
  const day = date.getDate();
  const key = `${year}-${pad2(month)}-${pad2(day)}`;

  const diffDays = Math.round(
    (localDayStartMs(now) - localDayStartMs(date)) / 86_400_000
  );

  if (diffDays === 0) {
    return { key, label: `Hôm nay · ${pad2(day)}/${pad2(month)}` };
  }
  if (diffDays === 1) {
    return { key, label: `Hôm qua · ${pad2(day)}/${pad2(month)}` };
  }
  return { key, label: `${pad2(day)}/${pad2(month)}/${year}` };
}

/**
 * Group items by local calendar day (newest day first, newest item first within each day).
 * Items with missing or unparseable timestamps are grouped under "Không rõ ngày" at the end.
 */
export function groupByRecordingDate<T>(
  items: readonly T[],
  getDateIso: (item: T) => string | null | undefined,
  now: Date = new Date()
): DateGroup<T>[] {
  const buckets = new Map<
    string,
    { label: string; items: { item: T; timeMs: number }[] }
  >();

  for (const item of items) {
    const raw = getDateIso(item);
    const parsed = raw ? new Date(raw) : null;
    const isValid = parsed !== null && !Number.isNaN(parsed.getTime());

    const info = isValid
      ? formatDayInfo(parsed, now)
      : { key: UNKNOWN_DATE_KEY, label: UNKNOWN_DATE_LABEL };
    const timeMs = isValid ? parsed.getTime() : Number.NEGATIVE_INFINITY;

    let bucket = buckets.get(info.key);
    if (!bucket) {
      bucket = { label: info.label, items: [] };
      buckets.set(info.key, bucket);
    }
    bucket.items.push({ item, timeMs });
  }

  const keys = Array.from(buckets.keys()).sort((a, b) => {
    if (a === UNKNOWN_DATE_KEY) return 1;
    if (b === UNKNOWN_DATE_KEY) return -1;
    return b.localeCompare(a);
  });

  return keys.map((key) => {
    const bucket = buckets.get(key)!;
    bucket.items.sort((a, b) => b.timeMs - a.timeMs);
    return {
      key,
      label: bucket.label,
      items: bucket.items.map((entry) => entry.item),
    };
  });
}
