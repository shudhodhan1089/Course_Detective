export const studyWeekdays = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
export const playbackSpeeds = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2]
export const minutesInDay = 1440
export const sessionsPerPage = 7

export interface StudyPreferences {
  dailyMinutes: number
  playbackSpeed: number
  readingMinutes: number
  revisionMinutes: number
  weekdays: number[]
}

const defaultPreferences: StudyPreferences = {
  dailyMinutes: 30,
  playbackSpeed: 1,
  readingMinutes: 5,
  revisionMinutes: 5,
  weekdays: [1, 2, 3, 4, 5],
}

interface StudyChapter {
  id: string
  title: string
  startSeconds: number
  endSeconds: number
  completed: boolean
}

type Activity = "Watch" | "Read" | "Revise"

interface Work {
  chapter: StudyChapter
  activity: Activity
  seconds: number
}

interface SessionItem {
  chapterId: string
  title: string
  activity: Activity
  seconds: number
  video?: { from: number; to: number }
}

interface Session {
  date: Date
  items: SessionItem[]
  seconds: number
}

function minutes(value: unknown, minimum: number, fallback: number) {
  return typeof value === "number" && Number.isInteger(value) && value >= minimum && value <= minutesInDay
    ? value
    : fallback
}

export function normalizeStudyPreferences(value: unknown): StudyPreferences {
  const saved = value && typeof value === "object" ? value as Partial<StudyPreferences> : {}
  const { dailyMinutes, readingMinutes, revisionMinutes, playbackSpeed, weekdays } = saved
  return {
    dailyMinutes: minutes(dailyMinutes, 1, defaultPreferences.dailyMinutes),
    readingMinutes: minutes(readingMinutes, 0, defaultPreferences.readingMinutes),
    revisionMinutes: minutes(revisionMinutes, 0, defaultPreferences.revisionMinutes),
    playbackSpeed: playbackSpeed && playbackSpeeds.includes(playbackSpeed) ? playbackSpeed : defaultPreferences.playbackSpeed,
    weekdays: Array.isArray(weekdays)
      ? [...new Set(weekdays.filter((weekday) => Number.isInteger(weekday) && weekday >= 0 && weekday <= 6))]
      : [...defaultPreferences.weekdays],
  }
}

export function buildStudySchedule(
  chapters: readonly StudyChapter[],
  preferences: StudyPreferences,
  today: Date,
  requestedPage = 0,
) {
  const { dailyMinutes, playbackSpeed, readingMinutes, revisionMinutes, weekdays } = preferences
  const work: Work[] = []
  for (const chapter of chapters) {
    const videoSeconds = chapter.endSeconds - chapter.startSeconds
    if (chapter.completed || !Number.isFinite(videoSeconds) || videoSeconds <= 0) continue
    work.push({ chapter, activity: "Watch", seconds: Math.ceil(videoSeconds / playbackSpeed) })
    if (readingMinutes) work.push({ chapter, activity: "Read", seconds: readingMinutes * 60 })
    if (revisionMinutes) work.push({ chapter, activity: "Revise", seconds: revisionMinutes * 60 })
  }

  const totalSeconds = work.reduce((seconds, item) => seconds + item.seconds, 0)
  const budget = dailyMinutes * 60
  const offsets = studyWeekdays.flatMap((_, offset) => (
    weekdays.includes((today.getDay() + offset) % 7) ? [offset] : []
  ))
  const sessionCount = offsets.length ? Math.ceil(totalSeconds / budget) : 0
  const pageCount = Math.ceil(sessionCount / sessionsPerPage)
  const page = Math.max(0, Math.min(requestedPage, pageCount - 1))
  const sessions: Session[] = []

  function dateAt(index: number) {
    const date = new Date(today)
    date.setHours(0, 0, 0, 0)
    date.setDate(date.getDate() + Math.floor(index / offsets.length) * 7 + offsets[index % offsets.length])
    return Number.isFinite(date.valueOf()) ? date : null
  }

  const firstSession = page * sessionsPerPage
  let used = 0
  let progress = firstSession * budget
  while (used < work.length && progress >= work[used].seconds) {
    progress -= work[used].seconds
    used++
  }

  const endSession = Math.min(firstSession + sessionsPerPage, sessionCount)
  for (let index = firstSession; index < endSession; index++) {
    const date = dateAt(index)
    if (!date) break
    const items: SessionItem[] = []
    let remaining = budget
    while (remaining > 0 && used < work.length) {
      const { chapter, activity, seconds } = work[used]
      const allocated = Math.min(remaining, seconds - progress)
      const item: SessionItem = { chapterId: chapter.id, title: chapter.title, activity, seconds: allocated }
      if (activity === "Watch") {
        item.video = {
          from: chapter.startSeconds + progress * playbackSpeed,
          to: Math.min(chapter.endSeconds, chapter.startSeconds + (progress + allocated) * playbackSpeed),
        }
      }
      items.push(item)
      remaining -= allocated
      progress += allocated
      if (progress === seconds) {
        used++
        progress = 0
      }
    }
    sessions.push({ date, items, seconds: budget - remaining })
  }

  return {
    totalSeconds,
    sessions,
    sessionCount,
    finish: sessionCount ? dateAt(sessionCount - 1) : null,
    page,
    pageCount,
  }
}
