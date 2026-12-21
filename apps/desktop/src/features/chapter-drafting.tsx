import { useEffect, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button } from "../components/ui"
import { describeError } from "../stores/library"

export interface ChapterChunkStatus {
  total: number
  completed: number
  status: "idle" | "running" | "paused" | "ready" | "blocked"
  retryAt?: string | null
  message?: string | null
  advanced?: boolean
  source?: "captions" | "video"
  skipped?: number
}

interface ChapterDraftingProps {
  courseId: string
  lessonId: string
  progress: ChapterChunkStatus
  hasCaptions: boolean
  available: boolean
  disabled: boolean
  onStatus: (status: ChapterChunkStatus | null) => void
  onRunningChange: (running: boolean) => void
  onDraftSaved: () => void
  onSessionExpired: () => void
  onConflict: () => void
}

export function ChapterDrafting({ courseId, lessonId, progress, hasCaptions, available, disabled, onStatus, onRunningChange, onDraftSaved, onSessionExpired, onConflict }: ChapterDraftingProps) {
  const [consent, setConsent] = useState(false)
  const [running, setRunning] = useState(false)
  const [pausing, setPausing] = useState(false)
  const [error, setError] = useState("")
  const [clock, setClock] = useState(Date.now)
  const mounted = useRef(false)
  const active = useRef(false)
  const stop = useRef(false)
  const retryMs = progress.retryAt ? Date.parse(progress.retryAt) : NaN
  const waiting = Number.isFinite(retryMs) && retryMs > Math.max(clock, Date.now())
  const finished = progress.completed === progress.total

  useEffect(() => {
    mounted.current = true
    function pauseIfHidden() {
      if (document.visibilityState === "hidden") stop.current = true
    }
    function pauseOffline() {
      stop.current = true
    }
    document.addEventListener("visibilitychange", pauseIfHidden)
    window.addEventListener("offline", pauseOffline)
    return () => {
      document.removeEventListener("visibilitychange", pauseIfHidden)
      window.removeEventListener("offline", pauseOffline)
      mounted.current = false
      stop.current = true
      if (active.current) onRunningChange(false)
    }
  }, [onRunningChange])

  useEffect(() => {
    if (!available) stop.current = true
  }, [available])

  useEffect(() => {
    stop.current = true
    setConsent(false)
  }, [hasCaptions])

  useEffect(() => {
    if (!waiting) return
    const delay = Math.min(Math.max(0, retryMs - Date.now() + 50), 2 ** 31 - 1)
    const timer = window.setTimeout(() => setClock(Date.now()), delay)
    return () => window.clearTimeout(timer)
  }, [waiting, retryMs, clock])

  function showError(issue: unknown) {
    const message = describeError(issue, "Chapter generation paused. Resume from the saved progress.")
    if (message === "AUTH_REQUIRED" || message === "Sign in to the cloud again to continue.") onSessionExpired()
    else if (message === "CONFLICT") {
      onConflict()
      setError("An unfinished draft may be blocking generation. Check the active draft above.")
    } else setError(message)
  }

  async function generate() {
    if (!available || disabled || !consent || waiting || active.current || finished) return
    active.current = true
    stop.current = false
    setRunning(true)
    setPausing(false)
    setError("")
    onRunningChange(true)
    let completed = progress.completed
    let unchanged = 0
    try {
      while (!stop.current && navigator.onLine && document.visibilityState === "visible") {
        const updated = await invoke<ChapterChunkStatus | null>("chapter_chunk_step", { courseId, lessonId, consent: true })
        if (!mounted.current) return
        onStatus(updated)
        setClock(Date.now())
        if (!updated) break
        const advanced = updated.completed > completed
        if (updated.status === "ready") onDraftSaved()
        completed = updated.completed
        if (updated.message === "CONFLICT" || updated.message === "AUTH_REQUIRED") showError(updated.message)
        if (updated.status !== "running" || updated.retryAt) break
        unchanged = advanced || updated.advanced ? 0 : unchanged + 1
        if (unchanged >= 3) {
          setError("Generation made no further progress. Resume to retry the saved segment.")
          break
        }
      }
    } catch (issue) {
      if (mounted.current) showError(issue)
    } finally {
      active.current = false
      if (mounted.current) {
        setRunning(false)
        setPausing(false)
        setConsent(false)
        onRunningChange(false)
      }
    }
  }

  const message = error || (progress.status !== "ready" && progress.message !== "CONFLICT" && progress.message !== "AUTH_REQUIRED" ? progress.message : "")

  return (
    <div className="cloud-checkpoint" aria-label="Chapter draft and quiz generation">
      <p role="status">{progress.completed} of {progress.total} segments processed.</p>
      {Boolean(progress.skipped) && <p>{progress.skipped} {progress.skipped === 1 ? "segment had" : "segments had"} no usable evidence.</p>}
      {running && <p role="status">{pausing ? "Pausing after the current request finishes." : "Keep this chapter open to continue generation."}</p>}
      {!finished && !running && progress.completed > 0 && <p>Your progress is saved on this device.</p>}
      {message && <p className="error-message" role="alert">{message}</p>}
      {waiting && <p>Retry available at <time dateTime={progress.retryAt ?? undefined}>{new Date(retryMs).toLocaleString()}</time>.</p>}
      {available && !finished && !running && (
        <label className="cloud-consent">
          <input type="checkbox" checked={consent} disabled={disabled || waiting} onChange={(event) => setConsent(event.target.checked)} />
          <span>{hasCaptions
            ? "I have permission to store this chapter's source details and captions in Supabase and send its captions to Google Gemini. Google may use the input and response to improve its products. Only share captions without personal, sensitive, or confidential information."
            : "I have permission to send this public YouTube link and the chapter's time ranges to Google Gemini and store the resulting evidence in Supabase. Google may use the input and response to improve its products. Only share material without personal, sensitive, or confidential information."}</span>
        </label>
      )}
      <div className="cloud-actions">
        {running ? (
          <Button variant="secondary" disabled={pausing} onClick={() => { stop.current = true; setPausing(true) }}>Pause generation</Button>
        ) : available && !finished && (
          <Button disabled={disabled || waiting || !consent} onClick={() => void generate()}>
            {progress.status === "idle" ? "Generate chapter draft and quiz" : "Resume chapter generation"}
          </Button>
        )}
      </div>
    </div>
  )
}
