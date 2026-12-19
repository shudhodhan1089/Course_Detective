export const chapterCounts = [3, 4, 5, 6, 7, 9] as const
export type ChapterCount = typeof chapterCounts[number]

export function timestampMs(seconds: number) {
  const ms = Math.round(seconds * 1000)
  return Number.isSafeInteger(ms) && ms >= 0 ? ms : NaN
}

export function splitChapterEnds(durationMs: number, count: ChapterCount) {
  if (!Number.isSafeInteger(durationMs) || durationMs < count * 1000) return []
  const base = Math.floor(durationMs / count)
  const remainder = durationMs % count
  return Array.from({ length: count }, (_, index) => {
    const ordinal = index + 1
    return ordinal * base + Math.min(ordinal, remainder)
  })
}

export function chapterRanges(endsMs: number[], durationMs: number) {
  if (endsMs.length === 0 || endsMs.at(-1) !== durationMs ||
    endsMs.some((end, index) => !Number.isSafeInteger(end) || end <= (endsMs[index - 1] ?? 0))) return null
  return endsMs.map((end, index) => ({
    startSeconds: (endsMs[index - 1] ?? 0) / 1000,
    endSeconds: end / 1000,
  }))
}
