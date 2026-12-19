import { useEffect, useId, useMemo, useRef, useState } from "react"
import type { FormEvent } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button, formatTime, parseTime } from "../components/ui"
import { describeError } from "../stores/library"
import { CaptionReferences } from "./lesson-citations"

interface TutorCitation {
  startMs: number
  endMs: number
  text: string
}

interface TutorReply {
  answer: string | null
  citations: (TutorCitation & { id?: string })[]
}

const videoWindowMs = 120_000

export function LessonTutor({ courseId, lessonId, hasCaptions, startSeconds, endSeconds, online, canReplay, onReplay }: {
  courseId: string
  lessonId: string
  hasCaptions: boolean
  startSeconds: number
  endSeconds: number
  online: boolean
  canReplay: boolean
  onReplay: (startSeconds: number, endSeconds: number) => void
}) {
  const id = useId()
  const [open, setOpen] = useState(false)
  const [available, setAvailable] = useState<boolean>()
  const [checkError, setCheckError] = useState("")
  const [question, setQuestion] = useState("")
  const [windowStart, setWindowStart] = useState("")
  const [consent, setConsent] = useState(false)
  const [answer, setAnswer] = useState<TutorReply>()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  const pending = useRef(false)
  const trimmed = question.trim()
  const tooLong = new TextEncoder().encode(trimmed).length > 500
  const chapterStart = Math.round(startSeconds * 1000)
  const chapterEnd = Math.round(endSeconds * 1000)
  const startMs = windowStart.trim() ? Math.round(parseTime(windowStart) * 1000) : chapterStart
  const validStart = Number.isSafeInteger(startMs) && startMs >= chapterStart && startMs < chapterEnd
  const endMs = Math.min(startMs + videoWindowMs, chapterEnd)
  const pickWindow = !hasCaptions && chapterEnd - chapterStart > videoWindowMs
  const citations = useMemo(() => new Map(answer?.citations.flatMap((cue) => cue.id ? [[cue.id, { ...cue, id: cue.id }] as const] : [])), [answer])
  const canAsk = online && available === true && Boolean(trimmed) && !tooLong && consent && !busy && (hasCaptions || validStart)

  useEffect(() => {
    if (!online || !open) return
    let active = true
    setCheckError("")
    void invoke<boolean>(hasCaptions ? "lesson_tutor_available" : "video_tutor_available").then(
      (value) => { if (active) setAvailable(value) },
      (issue) => { if (active) setCheckError(describeError(issue, "Could not check tutor availability.")) },
    )
    return () => { active = false }
  }, [open, online, hasCaptions])

  async function ask(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!canAsk || pending.current) return
    pending.current = true
    setBusy(true)
    setConsent(false)
    setError("")
    setAnswer(undefined)
    try {
      setAnswer(await invoke<TutorReply>(hasCaptions ? "ask_lesson_tutor" : "ask_video_tutor", {
        courseId, lessonId, question: trimmed, consent, ...(!hasCaptions ? { startMs } : {}),
      }))
    } catch (issue) {
      setError(describeError(issue, "The tutor could not answer. Try again later."))
    } finally {
      pending.current = false
      setBusy(false)
    }
  }

  return (
    <details className="lesson-tutor" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>Lesson tutor</summary>
      {!online && <p>The tutor needs a connection. Your saved study material is available offline.</p>}
      {online && open && available === undefined && !checkError && <p role="status">Checking tutor availability…</p>}
      {online && checkError && <p className="error-message" role="alert">{checkError}</p>}
      {online && available === false && <p>{hasCaptions ? "The tutor is unavailable on this cloud project." : "Link-only Ask Tutor is a Free preview for approved accounts."}</p>}
      {online && available && (
        <form onSubmit={ask}>
          {pickWindow && (
            <>
              <label htmlFor={`${id}-start`}>Video window start</label>
              <input id={`${id}-start`} type="text" value={windowStart} disabled={busy}
                placeholder={formatTime(startSeconds)} aria-describedby={`${id}-range`} aria-invalid={!validStart}
                onChange={(event) => { setWindowStart(event.target.value); setConsent(false) }} />
              <p className="field-hint" id={`${id}-range`}>{validStart
                ? `Ask about ${formatTime(startMs / 1000)} to ${formatTime(endMs / 1000)}.`
                : "Enter a time within this chapter, for example 12:30."}</p>
            </>
          )}
          <label htmlFor={id}>Question about this chapter</label>
          <textarea id={id} rows={3} maxLength={500} value={question} disabled={busy}
            onChange={(event) => setQuestion(event.target.value)} />
          {tooLong && <p role="status">Shorten the question before sending it.</p>}
          <label className="cloud-consent">
            <input type="checkbox" checked={consent} disabled={busy} onChange={(event) => setConsent(event.target.checked)} />
            <span>{hasCaptions
              ? "I agree to send this question and relevant captions from this chapter to Google Gemini. Google may use them to improve its products. Only share material you have permission to share."
              : "I agree to send this question and the public YouTube link with the selected time window to Google Gemini. Google may use the input and response to improve its products. Share only material you have permission to share and keep personal or confidential information out of your question."}</span>
          </label>
          <Button type="submit" disabled={!canAsk}>Ask tutor</Button>
        </form>
      )}
      {busy && <p role="status">{hasCaptions ? "Looking for an answer in the captions…" : "Looking for an answer in the video…"}</p>}
      {error && <p className="error-message" role="alert">{error}</p>}
      {answer && (
        <div className="tutor-answer" aria-live="polite">
          {answer.answer ? (
            <>
              <h3>Tutor answer</h3>
              <p>{answer.answer}</p>
              {hasCaptions ? <CaptionReferences evidenceIds={[...citations.keys()]} citations={citations}
                canReplay={canReplay} onReplay={onReplay} /> : (
                <div className="tutor-video-evidence">
                  <h4>AI-derived video evidence</h4>
                  <ul>{answer.citations.map((cue) => (
                    <li key={`${cue.startMs}:${cue.endMs}:${cue.text}`}>
                      <p>{cue.text}</p>
                      <Button variant="secondary" disabled={!canReplay}
                        onClick={() => onReplay(cue.startMs / 1000, cue.endMs / 1000)}>
                        Replay {formatTime(cue.startMs / 1000)}–{formatTime(cue.endMs / 1000)}
                      </Button>
                    </li>
                  ))}</ul>
                </div>
              )}
            </>
          ) : <p>{hasCaptions ? "The captions in this chapter do not contain enough evidence to answer." : "The tutor did not find enough evidence in this video window."}</p>}
        </div>
      )}
    </details>
  )
}
