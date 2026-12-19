import { useEffect, useId, useRef, useState } from "react"
import type { FormEvent } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button } from "../components/ui"
import { describeError } from "../stores/library"
import "../theme/lesson-quiz.css"
import "../theme/course-placement.css"

interface PlacementResult {
  correct: number
  total: number
  mastered: boolean
}

interface PlacementChapter {
  lessonId: string
  title: string
  available: boolean
  result: PlacementResult | null
}

interface PlacementQuiz {
  quizId: string
  questions: { prompt: string; options: string[] }[]
}

interface PlacementAttempt {
  lessonId: string
  title: string
  quiz: PlacementQuiz
}

function recommendation(result: PlacementResult) {
  return result.mastered ? "Mastered" : "Review recommended"
}

export function CoursePlacement({ courseId, revision }: { courseId: string; revision: number }) {
  const [opened, setOpened] = useState(false)
  const [chapters, setChapters] = useState<PlacementChapter[]>()
  const [lessonId, setLessonId] = useState("")
  const [attempt, setAttempt] = useState<PlacementAttempt>()
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState("")
  const [retry, setRetry] = useState(0)
  const dialog = useRef<HTMLDialogElement>(null)
  const starting = useRef(false)
  const heading = useId()
  const available = chapters?.filter((chapter) => chapter.available) ?? []
  const selected = available.find((chapter) => chapter.lessonId === lessonId) ?? available[0]
  const mastered = available.filter((chapter) => chapter.result?.mastered).length

  useEffect(() => {
    if (!opened) return
    let active = true
    void invoke<PlacementChapter[]>("get_course_placement", { courseId }).then(
      (result) => {
        if (active) {
          setChapters(result)
          setError("")
        }
      },
      (issue) => { if (active) setError(describeError(issue, "Could not read placement results.")) },
    )
    return () => { active = false }
  }, [opened, courseId, revision, retry])

  useEffect(() => {
    const window = dialog.current
    if (attempt && window && !window.open) window.showModal()
  }, [attempt])

  async function start() {
    if (!selected || starting.current) return
    starting.current = true
    setLoading(true)
    setError("")
    try {
      const quiz = await invoke<PlacementQuiz | null>("get_placement_quiz", {
        courseId, lessonId: selected.lessonId,
      })
      if (!quiz) throw new Error("This chapter has no saved questions. Refresh the placement test.")
      setAttempt({ lessonId: selected.lessonId, title: selected.title, quiz })
    } catch (issue) {
      setError(describeError(issue, "Could not open the placement test."))
    } finally {
      starting.current = false
      setLoading(false)
    }
  }

  function saveResult(lessonId: string, result: PlacementResult) {
    setChapters((previous) => previous?.map((chapter) =>
      chapter.lessonId === lessonId ? { ...chapter, result } : chapter))
  }

  return (
    <details className="course-placement" onToggle={(event) => { if (event.currentTarget.open) setOpened(true) }}>
      <summary>Placement test</summary>
      <div className="placement-options">
        {error && <p className="error-message" role="alert">{error} <Button variant="ghost" onClick={() => setRetry((value) => value + 1)}>Refresh</Button></p>}
        {!error && opened && !chapters && <p role="status">Opening placement results…</p>}
        {chapters && !available.length && <p>Placement tests become available when a chapter has saved quiz questions.</p>}
        {selected && (
          <>
            <p>Mastered {mastered} of {available.length} chapters with saved questions.</p>
            <label>Chapter to assess
              <select value={selected.lessonId} disabled={loading} onChange={(event) => setLessonId(event.target.value)}>
                {available.map((chapter) => (
                  <option key={chapter.lessonId} value={chapter.lessonId}>{chapter.title}{chapter.result ? ` (${recommendation(chapter.result)})` : ""}</option>
                ))}
              </select>
            </label>
            {selected.result && <p>{recommendation(selected.result)} · {selected.result.correct} of {selected.result.total} correct</p>}
            <Button variant="secondary" disabled={loading} onClick={() => void start()}>
              {loading ? "Opening questions…" : selected.result ? "Retake placement test" : "Start placement test"}
            </Button>
          </>
        )}
      </div>
      <dialog className="placement-dialog panel" aria-labelledby={heading} ref={dialog} onClose={() => setAttempt(undefined)}>
        <h2 id={heading}>{attempt?.title ?? "Placement test"}</h2>
        {attempt && (
          <PlacementQuestions key={attempt.quiz.quizId} attempt={attempt} courseId={courseId}
            onClose={() => dialog.current?.close()} onSaved={(result) => saveResult(attempt.lessonId, result)} />
        )}
      </dialog>
    </details>
  )
}

function PlacementQuestions({ attempt, courseId, onClose, onSaved }: {
  attempt: PlacementAttempt
  courseId: string
  onClose: () => void
  onSaved: (result: PlacementResult) => void
}) {
  const [choices, setChoices] = useState(() => attempt.quiz.questions.map(() => -1))
  const [result, setResult] = useState<PlacementResult>()
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState("")
  const submitting = useRef(false)
  const complete = choices.every((choice) => choice >= 0)

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!complete || submitting.current || result) return
    submitting.current = true
    setSaving(true)
    setError("")
    try {
      const outcome = await invoke<PlacementResult>("grade_placement_quiz", {
        courseId, lessonId: attempt.lessonId, quizId: attempt.quiz.quizId, choices,
      })
      setResult(outcome)
      onSaved(outcome)
    } catch (issue) {
      setError(describeError(issue, "Could not save your placement result."))
    } finally {
      setSaving(false)
      submitting.current = false
    }
  }

  return (
    <form className="lesson-quiz-form" onSubmit={(event) => void submit(event)}>
      {result ? (
        <p role="status">
          <strong>{recommendation(result)}</strong> · {result.correct} of {result.total} correct. Your chapter progress was preserved.
        </p>
      ) : (
        <>
          <p>Answer every question correctly to mark this chapter as mastered.</p>
          {attempt.quiz.questions.map(({ prompt, options }, index) => (
            <section className="quiz-question" key={prompt}>
              <fieldset disabled={saving}>
                <legend>{prompt}</legend>
                <div className="quiz-options">
                  {options.map((option, position) => (
                    <label key={option}>
                      <input type="radio" name={`placement-${index}`} checked={choices[index] === position}
                        onChange={() => setChoices((current) => current.map((choice, at) => at === index ? position : choice))} />
                      <span>{option}</span>
                    </label>
                  ))}
                </div>
              </fieldset>
            </section>
          ))}
        </>
      )}
      {error && <p className="error-message" role="alert">{error}</p>}
      <div className="dialog-actions">
        <Button variant="secondary" disabled={saving} onClick={onClose}>{result ? "Done" : "Cancel"}</Button>
        {!result && <Button type="submit" disabled={!complete || saving}>{saving ? "Saving answers…" : "Save result"}</Button>}
      </div>
    </form>
  )
}
