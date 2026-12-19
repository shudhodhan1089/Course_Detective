import assert from "node:assert/strict"
import test from "node:test"
import {
  buildStudySchedule, normalizeStudyPreferences, sessionsPerPage,
} from "../../apps/desktop/src/features/study-schedule-plan.ts"

const monday = new Date(2026, 11, 14, 17, 45)
const chapter = (id: string, startSeconds: number, endSeconds: number, completed = false) => ({
  id, title: id, startSeconds, endSeconds, completed,
})

test("skips completed chapters and carries watch, reading, and revision across the daily limit", () => {
  const preferences = normalizeStudyPreferences({
    dailyMinutes: 20, playbackSpeed: 2, readingMinutes: 5, revisionMinutes: 10, weekdays: [1, 3],
  })
  const schedule = buildStudySchedule([
    chapter("Done", 0, 1800, true), chapter("Study next", 1800, 5400),
  ], preferences, monday)
  assert.equal(schedule.totalSeconds, 45 * 60)
  assert.equal(schedule.sessionCount, 3)
  assert.deepEqual(schedule.sessions.map(({ date, seconds }) => [date.getDate(), date.getHours(), seconds]), [
    [14, 0, 1200], [16, 0, 1200], [21, 0, 300],
  ])
  assert.deepEqual(schedule.sessions.map(({ items }) => items.map(({ activity, seconds, video }) => [activity, seconds, video])), [
    [["Watch", 1200, { from: 1800, to: 4200 }]],
    [["Watch", 600, { from: 4200, to: 5400 }], ["Read", 300, undefined], ["Revise", 300, undefined]],
    [["Revise", 300, undefined]],
  ])
  assert.equal(schedule.finish?.getDate(), 21)
})

test("moves missed work to the next available day and recalculates from updated completion", () => {
  const preferences = normalizeStudyPreferences({
    dailyMinutes: 15, playbackSpeed: 1, readingMinutes: 0, revisionMinutes: 0, weekdays: [1, 3],
  })
  const first = chapter("First", 0, 900)
  const second = chapter("Second", 900, 1800)
  const tuesday = new Date(2026, 11, 15, 8)
  const original = buildStudySchedule([first, second], preferences, monday)
  const missed = buildStudySchedule([first, second], preferences, tuesday)
  const completed = buildStudySchedule([{ ...first, completed: true }, second], preferences, tuesday)
  assert.deepEqual(original.sessions.map(({ date }) => date.getDate()), [14, 16])
  assert.deepEqual(missed.sessions.map(({ date }) => date.getDate()), [16, 21])
  assert.deepEqual(completed.sessions.map(({ date, items }) => [date.getDate(), items[0].title]), [[16, "Second"]])
})

test("pages a long video without building every future session and clamps the last playback range", () => {
  const preferences = normalizeStudyPreferences({
    dailyMinutes: 20, playbackSpeed: 1.75, readingMinutes: 0, revisionMinutes: 0, weekdays: [1],
  })
  const lesson = chapter("Long", 0, 360000.125)
  const next = buildStudySchedule([lesson], preferences, monday, 1)
  const last = buildStudySchedule([lesson], preferences, monday, 100)
  assert.equal(next.sessions.length, sessionsPerPage)
  assert.equal(next.sessions[0].items[0].video?.from, 14700)
  assert.equal(last.page, last.pageCount - 1)
  assert.equal(last.sessions.at(-1)?.date.getTime(), last.finish?.getTime())
  assert.equal(last.sessions.at(-1)?.items.at(-1)?.video?.to, lesson.endSeconds)
})

test("handles empty availability and validates obsolete or invalid preferences", () => {
  const preferences = normalizeStudyPreferences({
    dailyMinutes: 0, playbackSpeed: "fast", readingMinutes: -5, revisionMinutes: null, weekdays: [2, 2, 9, "3"],
  })
  assert.deepEqual(preferences, {
    dailyMinutes: 30, playbackSpeed: 1, readingMinutes: 5, revisionMinutes: 5, weekdays: [2],
  })
  const noDays = buildStudySchedule([chapter("First", 0, 60)], { ...preferences, weekdays: [] }, monday)
  const done = buildStudySchedule([chapter("First", 0, 60, true)], preferences, monday)
  assert.equal(noDays.totalSeconds, 660)
  assert.equal(noDays.sessionCount, 0)
  assert.deepEqual(noDays.sessions, [])
  assert.equal(done.totalSeconds, 0)
  assert.equal(done.finish, null)
})
