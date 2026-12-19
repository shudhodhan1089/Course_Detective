import { useEffect, useState } from "react"
import type { FormEvent } from "react"
import { Button, formatTime } from "../components/ui"
import type { CourseDetail } from "../stores/library"
import {
  buildStudySchedule, minutesInDay, normalizeStudyPreferences, playbackSpeeds, studyWeekdays,
} from "./study-schedule-plan"
import "../theme/study-schedule.css"

const weekdayNames = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]
const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "full" })

function plannedTime(seconds: number) {
  const minutes = Math.floor(seconds / 60)
  const remainder = seconds % 60
  if (!minutes) return `${remainder} sec`
  return remainder ? `${minutes} min ${remainder} sec` : `${minutes} min`
}

function localToday() {
  return new Date().setHours(0, 0, 0, 0)
}

function localDateLabel(date: Date) {
  return [date.getFullYear(), date.getMonth() + 1, date.getDate()]
    .map((part, index) => String(part).padStart(index === 0 ? 4 : 2, "0")).join("-")
}

export function StudySchedule({ course }: { course: Pick<CourseDetail, "id" | "lessons"> }) {
  const storageKey = `study-schedule-v1:${course.id}`
  const [preferences, setPreferences] = useState(() => {
    try {
      const saved = window.localStorage.getItem(storageKey)
      return normalizeStudyPreferences(saved ? JSON.parse(saved) : null)
    } catch {
      return normalizeStudyPreferences(null)
    }
  })
  const [today, setToday] = useState(localToday)
  const [page, setPage] = useState(0)
  const [message, setMessage] = useState("")
  const [open, setOpen] = useState(false)
  const schedule = open ? buildStudySchedule(course.lessons, preferences, new Date(today), page) : null

  useEffect(() => {
    if (!open) return
    const refresh = () => setToday(localToday())
    const timer = window.setInterval(refresh, 60_000)
    window.addEventListener("focus", refresh)
    return () => {
      window.clearInterval(timer)
      window.removeEventListener("focus", refresh)
    }
  }, [open])

  function savePreferences(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const fields = new FormData(event.currentTarget)
    const next = normalizeStudyPreferences({
      dailyMinutes: Number(fields.get("dailyMinutes")),
      playbackSpeed: Number(fields.get("playbackSpeed")),
      readingMinutes: Number(fields.get("readingMinutes")),
      revisionMinutes: Number(fields.get("revisionMinutes")),
      weekdays: fields.getAll("weekday").map(Number),
    })
    setPreferences(next)
    setPage(0)
    try {
      window.localStorage.setItem(storageKey, JSON.stringify(next))
      setMessage("Schedule updated.")
    } catch {
      setMessage("Schedule updated for this session. Preferences could not be saved.")
    }
  }

  return (
    <details className="study-schedule" onToggle={(event) => {
      const expanded = event.currentTarget.open
      if (expanded) setToday(localToday())
      setOpen(expanded)
    }}>
      <summary>Study schedule</summary>
      <form className="study-preferences" onSubmit={savePreferences}>
        <label>Daily study minutes
          <input type="number" name="dailyMinutes" min="1" max={minutesInDay} required defaultValue={preferences.dailyMinutes} />
        </label>
        <label>Planning playback speed
          <select name="playbackSpeed" defaultValue={preferences.playbackSpeed}>
            {playbackSpeeds.map((speed) => <option key={speed} value={speed}>{speed}×</option>)}
          </select>
        </label>
        <label>Reading minutes per chapter
          <input type="number" name="readingMinutes" min="0" max={minutesInDay} required defaultValue={preferences.readingMinutes} />
        </label>
        <label>Revision minutes per chapter
          <input type="number" name="revisionMinutes" min="0" max={minutesInDay} required defaultValue={preferences.revisionMinutes} />
        </label>
        <fieldset>
          <legend>Study days</legend>
          {[1, 2, 3, 4, 5, 6, 0].map((day) => (
            <label key={day}>
              <input type="checkbox" name="weekday" value={day} aria-label={weekdayNames[day]} defaultChecked={preferences.weekdays.includes(day)} />
              <span>{studyWeekdays[day]}</span>
            </label>
          ))}
        </fieldset>
        <Button type="submit" variant="secondary">Update schedule</Button>
        {message && <p role="status">{message}</p>}
      </form>
      {schedule && <div className="study-schedule-plan">
        {!schedule.totalSeconds ? <p>All chapters complete.</p> : !schedule.sessionCount ? <p>Choose at least one study day.</p> : (
          <>
            <p>{plannedTime(schedule.totalSeconds)} remaining in {schedule.sessionCount} {schedule.sessionCount === 1 ? "session" : "sessions"}.</p>
            {schedule.finish && <p>Estimated finish <time dateTime={localDateLabel(schedule.finish)}>{dateFormat.format(schedule.finish)}</time></p>}
            <ol className="study-sessions">
              {schedule.sessions.map((session) => (
                <li key={session.date.getTime()}>
                  <strong><time dateTime={localDateLabel(session.date)}>{dateFormat.format(session.date)}</time></strong>
                  <span>{plannedTime(session.seconds)} planned</span>
                  <ul>
                    {session.items.map((item) => (
                      <li key={`${item.chapterId}:${item.activity}`}>
                        {item.activity} {item.title}
                        <span>{item.video
                          ? `${formatTime(item.video.from)}–${formatTime(item.video.to)}`
                          : plannedTime(item.seconds)}</span>
                      </li>
                    ))}
                  </ul>
                </li>
              ))}
            </ol>
            {schedule.pageCount > 1 && (
              <div className="pagination">
                <Button variant="ghost" disabled={schedule.page === 0} onClick={() => setPage(schedule.page - 1)}>Previous sessions</Button>
                <Button variant="ghost" disabled={schedule.page === schedule.pageCount - 1} onClick={() => setPage(schedule.page + 1)}>Next sessions</Button>
              </div>
            )}
          </>
        )}
      </div>}
    </details>
  )
}
