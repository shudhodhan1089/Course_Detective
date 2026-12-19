import assert from "node:assert/strict";
import test from "node:test";
import {
  chapterCounts,
  chapterRanges,
  splitChapterEnds,
  timestampMs,
} from "../../apps/desktop/src/features/chapter-split.ts";

test("a three-hour source offers all six presets, including 4, 5 and 7 chapters", () => {
  const durationMs = 3 * 3600 * 1000;
  assert.deepEqual(chapterCounts, [3, 4, 5, 6, 7, 9]);
  assert.deepEqual(
    chapterCounts.map((count) => {
      const ends = splitChapterEnds(durationMs, count);
      assert.equal(ends.length, count);
      assert.equal(ends.at(-1), durationMs);
      return ends[0];
    }),
    [3_600_000, 2_700_000, 2_160_000, 1_800_000, 1_542_858, 1_200_000],
  );
});

test("odd and long durations retain exact contiguous millisecond coverage", () => {
  const durationMs = 100 * 3600 * 1000 + 17;
  for (const count of chapterCounts) {
    const ranges = chapterRanges(
      splitChapterEnds(durationMs, count),
      durationMs,
    )!;
    assert.equal(ranges[0].startSeconds, 0);
    assert.equal(timestampMs(ranges.at(-1)!.endSeconds), durationMs);
    const lengths = ranges.map(({ startSeconds, endSeconds }, index) => {
      if (index > 0) assert.equal(startSeconds, ranges[index - 1].endSeconds);
      return timestampMs(endSeconds) - timestampMs(startSeconds);
    });
    assert.ok(Math.max(...lengths) - Math.min(...lengths) <= 1);
  }
});

test("editing a boundary moves the next start and invalid boundaries cannot save", () => {
  const durationMs = 10_000;
  assert.deepEqual(chapterRanges([2500, 7200, 10_000], durationMs), [
    { startSeconds: 0, endSeconds: 2.5 },
    { startSeconds: 2.5, endSeconds: 7.2 },
    { startSeconds: 7.2, endSeconds: 10 },
  ]);
  for (
    const ends of [
      [],
      [0, 5000, 10_000],
      [2000, 2000, 10_000],
      [9000, 2000, 10_000],
      [3000, 5000, 9000],
      [NaN, 5000, 10_000],
    ]
  ) {
    assert.equal(chapterRanges(ends, durationMs), null);
  }
  assert.deepEqual(splitChapterEnds(8999, 9), []);
  assert.deepEqual(splitChapterEnds(NaN, 3), []);
});
