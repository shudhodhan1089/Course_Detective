import { useEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { describeError } from "../stores/library"

interface Activity {
  quizAttempts: number
  quizAnswers: number
  quizCorrect: number
  flashcardReviews: number
  flashcardsDue: number
  activeStudyMs: number
}

export function StudyActivity({ courseId, revision }: { courseId: string; revision: number }) {
  const [open, setOpen] = useState(false)
  const [activity, setActivity] = useState<Activity>()
  const [error, setError] = useState("")

  useEffect(() => {
    if (!open) return
    let active = true
    void invoke<Activity>("get_study_activity", { courseId }).then(
      (result) => {
        if (active) {
          setActivity(result)
          setError("")
        }
      },
      (issue) => { if (active) setError(describeError(issue, "Could not read study activity.")) },
    )
    return () => { active = false }
  }, [courseId, open, revision])

  return (
    <details className="study-activity" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>Study activity</summary>
      {error ? <p role="alert">{error}</p> : activity ? (
        <dl>
          <div><dt title="Time spent interacting with the visible course workspace">Active study</dt>
            <dd>{Math.floor((activity.activeStudyMs ?? 0) / 60_000)} min {Math.floor((activity.activeStudyMs ?? 0) / 1000) % 60} sec</dd></div>
          <div><dt>Quiz attempts</dt><dd>{activity.quizAttempts}</dd></div>
          <div><dt>Correct answers</dt><dd>{activity.quizCorrect} of {activity.quizAnswers}</dd></div>
          <div><dt>Flashcard reviews</dt><dd>{activity.flashcardReviews}</dd></div>
          <div><dt>Flashcards due</dt><dd>{activity.flashcardsDue}</dd></div>
        </dl>
      ) : <p role="status">Loading activity…</p>}
    </details>
  )
}
