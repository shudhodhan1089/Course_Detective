import { useEffect, useMemo, useRef, useState } from "react"
import type { FormEvent } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button } from "../components/ui"
import { describeError } from "../stores/library"
import { CaptionReferences, useLessonCitations } from "./lesson-citations"
import "../theme/lesson-quiz.css"

interface QuizGrade {
  correct: number
  total: number
  items: { selectedIndex: number; correctIndex: number; explanation: string; evidenceIds: string[] }[]
}

interface SavedQuiz {
  quizId: string
  questions: { prompt: string; options: string[] }[]
  lastGrade: QuizGrade | null
}

interface QuizScope {
  courseId: string
  lessonId: string
  canReplay: boolean
  onReplay: (startSeconds: number, endSeconds: number) => void
  onGradeSaved: () => void
}

export function LessonQuiz({ courseId, lessonId, canReplay, onReplay, onGradeSaved, revision }: QuizScope & { revision: number }) {
  const [opened, setOpened] = useState(false)
  const [quiz, setQuiz] = useState<SavedQuiz | null>()
  const [error, setError] = useState("")
  const [retry, setRetry] = useState(0)

  useEffect(() => {
    if (!opened) return
    let active = true
    void invoke<SavedQuiz | null>("get_lesson_quiz", { courseId, lessonId }).then(
      (result) => {
        if (active) {
          setQuiz(result)
          setError("")
        }
      },
      (issue) => { if (active) setError(describeError(issue, "Could not read this chapter's quiz.")) },
    )
    return () => { active = false }
  }, [courseId, lessonId, opened, revision, retry])

  return (
    <details className="lesson-quiz panel" onToggle={(event) => { if (event.currentTarget.open) setOpened(true) }}>
      <summary>Lesson quiz</summary>
      <div className="lesson-quiz-body">
        {error && (
          <p className="error-message" role="alert">
            {error} <Button variant="secondary" onClick={() => setRetry((value) => value + 1)}>Retry quiz</Button>
          </p>
        )}
        {opened && quiz === undefined && !error && <p role="status">Opening saved quiz…</p>}
        {quiz === null && <p>Generate a lesson draft with enough source evidence to get a quiz for this chapter.</p>}
        {quiz && <QuizAttempt key={quiz.quizId} quiz={quiz} courseId={courseId} lessonId={lessonId}
          canReplay={canReplay} onReplay={onReplay} onGradeSaved={onGradeSaved} />}
      </div>
    </details>
  )
}

function newAttemptId() {
  const bytes = crypto.getRandomValues(new Uint8Array(16))
  bytes[6] = (bytes[6] & 0x0f) | 0x40
  bytes[8] = (bytes[8] & 0x3f) | 0x80
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("")
  return [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)].join("-")
}

function QuizAttempt({ quiz, courseId, lessonId, canReplay, onReplay, onGradeSaved }: QuizScope & { quiz: SavedQuiz }) {
  const [choices, setChoices] = useState<number[]>(() => quiz.questions.map(() => -1))
  const [grade, setGrade] = useState(quiz.lastGrade)
  const [error, setError] = useState("")
  const [checking, setChecking] = useState(false)
  const operation = useRef(false)
  const attempt = useRef<{ id: string; signature: string } | null>(null)
  const ids = useMemo(() => [...new Set(grade?.items.flatMap((item) => item.evidenceIds) ?? [])], [grade])
  const references = useLessonCitations(courseId, lessonId, ids)
  const complete = choices.every((choice) => choice >= 0)

  async function gradeAnswers(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (operation.current || !complete || grade) return
    operation.current = true
    setChecking(true)
    setError("")
    try {
      const signature = choices.join(",")
      if (attempt.current?.signature !== signature) attempt.current = { id: newAttemptId(), signature }
      setGrade(await invoke<QuizGrade>("grade_lesson_quiz", {
        courseId, lessonId, quizId: quiz.quizId, attemptId: attempt.current.id, choices,
      }))
      onGradeSaved()
    } catch (issue) {
      setError(describeError(issue, "Could not save your quiz attempt."))
    } finally {
      operation.current = false
      setChecking(false)
    }
  }

  function tryAgain() {
    attempt.current = null
    setChoices(quiz.questions.map(() => -1))
    setGrade(null)
    setError("")
  }

  return (
    <form className="lesson-quiz-form" onSubmit={(event) => void gradeAnswers(event)}>
      {grade && <p role="status"><strong>{grade.correct} of {grade.total} correct</strong></p>}
      {quiz.questions.map(({ prompt, options }, index) => {
        const outcome = grade?.items[index]
        return (
          <section key={index} className="quiz-question">
            <fieldset disabled={checking || grade !== null}>
              <legend>{prompt}</legend>
              <div className="quiz-options">
                {options.map((option, position) => (
                  <label key={position}>
                    <input type="radio" name={`question-${index}`} checked={(outcome?.selectedIndex ?? choices[index]) === position}
                      onChange={() => setChoices((previous) => previous.map((choice, item) => item === index ? position : choice))} />
                    <span>{option}</span>
                  </label>
                ))}
              </div>
            </fieldset>
            {outcome && (
              <div className="quiz-feedback">
                <strong>{outcome.selectedIndex === outcome.correctIndex ? "Correct" : "Incorrect"}</strong>
                <p>Correct answer<strong> {options[outcome.correctIndex]}</strong></p>
                <p>{outcome.explanation}</p>
              </div>
            )}
            {outcome && (
              <div className="quiz-citations">
                <CaptionReferences evidenceIds={outcome.evidenceIds} citations={references?.citations}
                  canReplay={canReplay} onReplay={onReplay} />
              </div>
            )}
          </section>
        )
      })}
      {references?.incomplete && <p>Some caption references could not be opened.</p>}
      {error && <p role="alert" className="error-message">{error}</p>}
      {grade
        ? <Button variant="secondary" onClick={tryAgain}>Try again</Button>
        : <Button type="submit" disabled={!complete || checking}>{checking ? "Saving answers…" : "Check answers"}</Button>}
    </form>
  )
}
