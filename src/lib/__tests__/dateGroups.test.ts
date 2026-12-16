import { describe, expect, it } from "vitest";
import { groupByRecordingDate } from "../dateGroups";

interface SampleVideo {
  id: string;
  startedAt: string;
}

describe("groupByRecordingDate", () => {
  const now = new Date(2026, 11, 15, 23, 30, 0); // 15/12/2026 local

  it("groups items by local calendar day in descending order", () => {
    const items: SampleVideo[] = [
      { id: "older", startedAt: new Date(2026, 11, 12, 10, 0, 0).toISOString() },
      { id: "today-early", startedAt: new Date(2026, 11, 15, 9, 0, 0).toISOString() },
      { id: "yesterday", startedAt: new Date(2026, 11, 14, 20, 58, 8).toISOString() },
      { id: "today-late", startedAt: new Date(2026, 11, 15, 22, 9, 39).toISOString() },
    ];

    const groups = groupByRecordingDate(items, (v) => v.startedAt, now);

    expect(groups.map((g) => g.key)).toEqual([
      "2026-12-15",
      "2026-12-14",
      "2026-12-12",
    ]);
    expect(groups.map((g) => g.label)).toEqual([
      "Hôm nay · 15/12",
      "Hôm qua · 14/12",
      "12/12/2026",
    ]);
    expect(groups[0].items.map((v) => v.id)).toEqual([
      "today-late",
      "today-early",
    ]);
  });

  it("places invalid or missing timestamps into an unknown group at the end", () => {
    const items: SampleVideo[] = [
      { id: "bad", startedAt: "not-a-date" },
      { id: "today", startedAt: new Date(2026, 11, 15, 12, 0, 0).toISOString() },
    ];

    const groups = groupByRecordingDate(items, (v) => v.startedAt, now);

    expect(groups).toHaveLength(2);
    expect(groups[0].key).toBe("2026-12-15");
    expect(groups[1]).toEqual({
      key: "unknown",
      label: "Không rõ ngày",
      items: [{ id: "bad", startedAt: "not-a-date" }],
    });
  });

  it("returns empty array when given no items", () => {
    expect(groupByRecordingDate([], () => "", now)).toEqual([]);
  });
});
