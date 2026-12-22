import { describe, expect, it } from "vitest";
import type { ActivityDay } from "./api";
import {
  activityGrid,
  activityLevel,
  activityMonths,
  debounce,
  formatBytes,
  formatClock,
  recordingElapsed,
  stemTitle,
  withTitle,
  folderOf,
  gitStatusOf,
  greeting,
  isoDate,
  isUntitled,
  naturalCompare,
  parseIsoDate,
  relativeTime,
  remapPath,
  stem,
  currentHeading,
  readingMinutes,
} from "./util";

describe("naturalCompare", () => {
  it("sorts numbers naturally and ignores case", () => {
    const list = ["Note 10", "note 2", "Note 1", "apple", "Banana"];
    expect([...list].sort(naturalCompare)).toEqual(["apple", "Banana", "Note 1", "note 2", "Note 10"]);
  });
});

describe("paths", () => {
  it("splits folders and stems", () => {
    expect(folderOf("trips/Lisbon.md")).toBe("trips");
    expect(folderOf("Welcome.md")).toBe("");
    expect(stem("trips/Lisbon.md")).toBe("Lisbon");
    expect(stem(".hidden")).toBe(".hidden");
  });
  it("detects Untitled notes", () => {
    expect(isUntitled("Untitled.md")).toBe(true);
    expect(isUntitled("work/Untitled 3.md")).toBe(true);
    expect(isUntitled("Untitled thoughts.md")).toBe(false);
  });
  it("remaps paths after renames and folder moves", () => {
    expect(remapPath("a/b.md", "a/b.md", "c/b.md")).toBe("c/b.md");
    expect(remapPath("a/b/c.md", "a/b", "x/b")).toBe("x/b/c.md");
    expect(remapPath("a/bb/c.md", "a/b", "x/b")).toBe("a/bb/c.md");
  });
});

describe("relativeTime", () => {
  const now = new Date(2026, 11, 2, 15, 0, 0).getTime();
  it("formats recent times", () => {
    expect(relativeTime(now - 10_000, now)).toBe("just now");
    expect(relativeTime(now - 5 * 60_000, now)).toBe("5m ago");
    expect(relativeTime(now - 3 * 3_600_000, now)).toBe("3h ago");
  });
  it("formats days and dates", () => {
    expect(relativeTime(new Date(2026, 11, 1, 20, 0).getTime(), now)).toBe("yesterday");
    expect(relativeTime(new Date(2026, 10, 28, 12, 0).getTime(), now)).toBe("4d ago");
    expect(relativeTime(new Date(2026, 2, 4).getTime(), now)).toBe("Mar 4");
    expect(relativeTime(new Date(2025, 2, 4).getTime(), now)).toBe("Mar 4, 2025");
  });
  it("never goes negative for future times", () => {
    expect(relativeTime(now + 60_000, now)).toBe("just now");
  });
});

function days(endIso: string, n: number): ActivityDay[] {
  const end = parseIsoDate(endIso);
  const out: ActivityDay[] = [];
  for (let i = n - 1; i >= 0; i--) {
    const d = new Date(end.getFullYear(), end.getMonth(), end.getDate() - i);
    out.push({ date: isoDate(d), count: i % 3, notes: [] });
  }
  return out;
}

describe("activity grid", () => {
  it("lays 112 days out as Monday-first week columns", () => {
    // 2026-12-02 is a Wednesday; 111 days earlier is Thursday 2026-08-13.
    const ds = days("2026-12-02", 112);
    expect(ds[0].date).toBe("2026-08-13");
    const weeks = activityGrid(ds);
    expect(weeks.every((w) => w.length === 7)).toBe(true);
    // Thursday → 3 leading blanks (Mon, Tue, Wed).
    expect(weeks[0].slice(0, 3)).toEqual([null, null, null]);
    expect(weeks[0][3]?.date).toBe("2026-08-13");
    // Last day Wednesday → index 2 of the last week, then 4 trailing blanks.
    const last = weeks[weeks.length - 1];
    expect(last[2]?.date).toBe("2026-12-02");
    expect(last.slice(3)).toEqual([null, null, null, null]);
    expect(weeks.flat().filter(Boolean)).toHaveLength(112);
    expect(weeks).toHaveLength(17);
  });

  it("handles DST changes by calendar dates", () => {
    const ds = days("2026-11-10", 30); // crosses the end of DST in late October
    const flat = activityGrid(ds).flat().filter(Boolean) as ActivityDay[];
    expect(new Set(flat.map((d) => d.date)).size).toBe(30);
  });

  it("is empty for no days", () => {
    expect(activityGrid([])).toEqual([]);
  });

  it("labels the first column of each month", () => {
    const weeks = activityGrid(days("2026-12-02", 112));
    const labels = activityMonths(weeks).filter(Boolean);
    expect(labels).toEqual(["Aug", "Sep", "Oct", "Nov", "Dec"]);
  });

  it("leaves out the first column's month when the next one starts a column later", () => {
    // 112 days to 2026-12-14 start on Mon 2026-08-24; September begins in the second column.
    const labels = activityMonths(activityGrid(days("2026-12-14", 112)));
    expect(labels.slice(0, 2)).toEqual([null, "Sep"]);
    expect(labels.filter(Boolean)).toEqual(["Sep", "Oct", "Nov", "Dec"]);
  });

  it("maps counts to 0–4 levels", () => {
    expect(activityLevel(0, 10)).toBe(0);
    expect(activityLevel(1, 10)).toBe(1);
    expect(activityLevel(5, 10)).toBe(2);
    expect(activityLevel(10, 10)).toBe(4);
    expect(activityLevel(3, 0)).toBe(0);
  });
});

describe("debounce", () => {
  it("runs once after the pause and supports flush / cancel", async () => {
    let calls: number[] = [];
    const d = debounce((n: number) => calls.push(n), 10);
    d(1);
    d(2);
    expect(d.pending()).toBe(true);
    d.flush();
    expect(calls).toEqual([2]);
    d(3);
    d.cancel();
    await new Promise((r) => setTimeout(r, 20));
    expect(calls).toEqual([2]);
    calls = [];
  });
});

describe("gitStatusOf", () => {
  const git = {
    paths: { "a.md": "modified", work: "added", "work/new.md": "added", drafts: "added", build: "ignored" },
    trees: { drafts: "added", build: "ignored" },
  } as const;

  it("uses an entry's own status, else the untracked / ignored folder holding it", () => {
    expect(gitStatusOf(git, "a.md")).toBe("modified");
    expect(gitStatusOf(git, "work")).toBe("added");
    expect(gitStatusOf(git, "work/old.md")).toBeUndefined();
    expect(gitStatusOf(git, "drafts/x/y.md")).toBe("added");
    expect(gitStatusOf(git, "build/out.md")).toBe("ignored");
    expect(gitStatusOf(null, "a.md")).toBeUndefined();
  });
});

describe("titles", () => {
  it("shows underscores of a file name as spaces", () => {
    expect(stemTitle("trips/Lisbon_trip.md")).toBe("Lisbon trip");
  });

  it("retitles one note of the tree, sharing the rest", () => {
    const note = (path: string, title: string) => ({ name: path.split("/").pop()!, path, kind: "note" as const, title, modified: 0, children: [] });
    const other = note("b.md", "B");
    const tree = {
      name: "ws", path: "", kind: "folder" as const, title: "ws", modified: 0,
      children: [{ name: "f", path: "f", kind: "folder" as const, title: "f", modified: 0, children: [note("f/a.md", "A")] }, other],
    };
    const next = withTitle(tree, "f/a.md", "A2");
    expect(next.children[0].children[0].title).toBe("A2");
    expect(next.children[1]).toBe(other);
    expect(tree.children[0].children[0].title).toBe("A");
    expect(withTitle(next, "f/a.md", "A2")).toBe(next);
    expect(withTitle(tree, "missing.md", "X")).toBe(tree);
  });
});

describe("greeting", () => {
  it("follows the time of day", () => {
    expect([4, 5, 11, 12, 17, 18, 23, 0].map(greeting)).toEqual([
      "Good evening",
      "Good morning",
      "Good morning",
      "Good afternoon",
      "Good afternoon",
      "Good evening",
      "Good evening",
      "Good evening",
    ]);
  });
});

describe("recording clock", () => {
  it("formats minutes and hours", () => {
    expect(formatClock(0)).toBe("0:00");
    expect(formatClock(7_900)).toBe("0:07");
    expect(formatClock(754_000)).toBe("12:34");
    expect(formatClock(3_723_000)).toBe("1:02:03");
    expect(formatClock(-5)).toBe("0:00");
  });

  it("counts from the start while recording, then stays", () => {
    const start = 1_000_000;
    expect(recordingElapsed({ state: "recording", started_at: start, elapsed_ms: 2_000 }, start + 65_000)).toBe(65_000);
    // A status sent later than the local clock (skew) never makes the time go back.
    expect(recordingElapsed({ state: "recording", started_at: start, elapsed_ms: 9_000 }, start + 5_000)).toBe(9_000);
    expect(recordingElapsed({ state: "finishing", started_at: start, elapsed_ms: 42_000 }, start + 99_000)).toBe(42_000);
    expect(recordingElapsed({ state: "idle", started_at: null, elapsed_ms: 0 }, start)).toBe(0);
  });
});

describe("formatBytes", () => {
  it("rounds to a readable unit", () => {
    expect(formatBytes(268)).toBe("268 B");
    expect(formatBytes(816_730)).toBe("817 KB");
    expect(formatBytes(1_614_794_610)).toBe("1.6 GB");
    expect(formatBytes(25_400_000)).toBe("25 MB");
  });
});

describe("note panel", () => {
  it("finds the heading whose section holds a line", () => {
    const hs = [{ line: 2 }, { line: 5 }, { line: 9 }];
    expect([0, 2, 4, 5, 8, 9, 50].map((l) => currentHeading(hs, l))).toEqual([-1, 0, 0, 1, 1, 2, 2]);
    expect(currentHeading([], 3)).toBe(-1);
  });

  it("rounds the reading time up, at least a minute", () => {
    expect([0, 200, 201, 1000].map(readingMinutes)).toEqual([1, 1, 2, 5]);
  });
});
