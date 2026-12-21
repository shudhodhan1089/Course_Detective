import { useEffect, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button } from "../components/ui"
import { describeError } from "../stores/library"

interface CourseGenerationView {
  sessionRevision: number
  progress: {
    total: number
    ready: number
    next: {
      title: string
      status: string | null
      waiting: boolean
      retryAt: string | null
      chunkProgress?: { completed: number; total: number }
    } | null
  }
  error?: string
  advanced?: boolean
}

export function CourseDrafting({ courseId, lessonStatus, disabled, onRunningChange, onDraftSaved, onSessionExpired, onConflict, refresh }: {
  courseId: string
  lessonStatus?: string
  disabled: boolean
  onRunningChange: (running: boolean) => void
  onDraftSaved: () => void
  onSessionExpired: () => void
  onConflict: () => void
  refresh: number
}) {
  const [view, setView] = useState<CourseGenerationView>()
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState("")
  const [consent, setConsent] = useState(false)
  const [running, setRunning] = useState(false)
  const [pausing, setPausing] = useState(false)
  const [revision, setRevision] = useState(0)
  const [clock, setClock] = useState(Date.now)
  const mounted = useRef(false)
  const stop = useRef(false)
  const activeRun = useRef(false)
  const next = view?.progress.next
  const retryMs = next?.retryAt ? Date.parse(next.retryAt) : NaN
  const waiting = next?.waiting && (!Number.isFinite(retryMs) || retryMs > clock)

  useEffect(() => {
    mounted.current = true
    function pauseIfHidden() {
      if (activeRun.current && document.visibilityState === "hidden") stop.current = true
    }
    document.addEventListener("visibilitychange", pauseIfHidden)
    return () => {
      document.removeEventListener("visibilitychange", pauseIfHidden)
      mounted.current = false
      stop.current = true
      if (activeRun.current) onRunningChange(false)
    }
  }, [onRunningChange])

  useEffect(() => {
    let active = true
    void invoke<CourseGenerationView>("course_generation_status", { courseId }).then(
      (current) => {
        if (active) {
          setView(current)
          setError("")
        }
      },
      (issue) => {
        if (!active) return
        const message = describeError(issue, "Could not read the course's saved progress.")
        if (message === "Sign in to the cloud again to continue.") onSessionExpired()
        else setError(message)
      },
    ).finally(() => { if (active) setLoading(false) })
    return () => { active = false }
  }, [courseId, lessonStatus, revision, onSessionExpired, refresh])

  useEffect(() => {
    if (!waiting || !Number.isFinite(retryMs)) return
    const delay = Math.max(0, Math.min(retryMs - Date.now() + 50, 2 ** 31 - 1))
    const timer = window.setTimeout(() => setClock(Date.now()), delay)
    return () => window.clearTimeout(timer)
  }, [waiting, retryMs, clock])

  async function generate() {
    if (!view?.progress.next || !consent || waiting || disabled || activeRun.current) return
    activeRun.current = true
    stop.current = false
    setError("")
    setRunning(true)
    setPausing(false)
    onRunningChange(true)
    let current = view
    try {
      while (!stop.current && navigator.onLine && document.visibilityState === "visible" && current.progress.next) {
        const updated = await invoke<CourseGenerationView>("course_generation_step", {
          courseId, sessionRevision: current.sessionRevision, consent: true,
        })
        if (!mounted.current) return
        setView(updated)
        setClock(Date.now())
        const chapterReady = updated.progress.ready > current.progress.ready
        if (chapterReady) onDraftSaved()
        if (updated.error === "CONFLICT") {
          onConflict()
          setError("An unfinished draft may be blocking this course. Check the active draft above.")
        } else if (updated.error) setError(updated.error)
        if ((!chapterReady && !updated.advanced) || updated.error || updated.progress.next?.waiting) break
        current = updated
      }
    } catch (issue) {
      if (!mounted.current) return
      const message = describeError(issue, "Course generation paused. Resume to retry the saved chapter.")
      if (message === "Sign in to the cloud again to continue.") onSessionExpired()
      else setError(message)
    } finally {
      activeRun.current = false
      if (mounted.current) {
        onRunningChange(false)
        setRunning(false)
        setPausing(false)
        setConsent(false)
      }
    }
  }

  return (
    <details className="cloud-setup course-drafting">
      <summary>Generate course drafts</summary>
      <div className="course-drafting-body">
        {loading && <p role="status">Checking saved course drafts…</p>}
        {error && <p className="error-message" role="alert">{error}</p>}
        {!loading && !view && <Button variant="secondary" onClick={() => {
          setLoading(true)
          setRevision((value) => value + 1)
        }}>Check progress again</Button>}
        {view && (
          <>
            <p aria-live="polite">{view.progress.ready} of {view.progress.total} chapter drafts ready.</p>
            {next && <p>{running ? "Working on" : "Next chapter"} {next.title}</p>}
            {next?.chunkProgress && (
              <p>{next.chunkProgress.completed} of {next.chunkProgress.total} segments processed.</p>
            )}
            {next && running && !pausing && <p>Keep this chapter open to continue through the course.</p>}
            {waiting && next?.retryAt && <p>Retry available at <time dateTime={next.retryAt}>{new Date(retryMs).toLocaleString()}</time>.</p>}
            {pausing && <p role="status">{next?.chunkProgress ? "Pausing after the current request finishes." : "Pausing after the current chapter finishes."}</p>}
            {next && !running && (
              <label className="cloud-consent">
                <input type="checkbox" checked={consent} disabled={disabled || waiting} onChange={(event) => setConsent(event.target.checked)} />
                <span>I have permission to store course captions and source details in Supabase and send captions to Gemini, including brief excerpts from adjacent chapters. Google may use this content and its responses to improve products. These captions contain no personal, sensitive, or confidential information.</span>
              </label>
            )}
            {running ? (
              <Button variant="secondary" disabled={pausing} onClick={() => { stop.current = true; setPausing(true) }}>
                {next?.chunkProgress ? "Pause generation" : "Pause after this chapter"}
              </Button>
            ) : next && (
              <Button disabled={disabled || waiting || !consent} onClick={() => void generate()}>
                {view.progress.ready > 0 || next.status ? "Resume course generation" : "Generate remaining drafts"}
              </Button>
            )}
          </>
        )}
      </div>
    </details>
  )
}
