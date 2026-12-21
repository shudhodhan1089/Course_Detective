import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react"
import type { FormEvent } from "react"
import { invoke } from "@tauri-apps/api/core"
import { LessonTutor } from "./lesson-tutor"
import { CloudAccount } from "./cloud-account"
import { CloudSync } from "./cloud-sync"
import { ActiveDraftRecovery } from "./active-draft-recovery"
import { Cloud, LogOut, RefreshCw } from "lucide-react"
import { Button, formatTime, parseTime } from "../components/ui"
import { describeError } from "../stores/library"
import { CourseDrafting } from "./course-drafting"
import { ChapterDrafting } from "./chapter-drafting"
import type { ChapterChunkStatus } from "./chapter-drafting"
import { CaptionReferences, useLessonCitations } from "./lesson-citations"
import "../theme/cloud-generation.css"

interface CloudGenerationProps {
  courseId: string
  lessonId: string
  chapterCount: number
  startSeconds: number
  endSeconds: number
  hasCaptions: boolean
  online: boolean
  canReplay: boolean
  onReplay: (startSeconds: number, endSeconds: number) => void
  onDraftSaved: () => void
  onSynced: () => Promise<void>
  beforeSync: () => Promise<void>
  onSyncBusy: (busy: boolean) => void
  onOpenDraft: (courseId: string, lessonId: string) => void
}

interface CloudSession {
  projectUrl: string
  email: string
}

interface Draft {
  title: string
  objectives: string[]
  summary: string
  sections: { heading: string; body: string; evidenceIds: string[] }[]
}

type JobStatus = "queued" | "generating" | "paused_quota" | "ready" | "failed" | "cancelled"
type Action = "read" | "create" | "step" | "cancel"
type Operation = Action | "sign-in" | "sign-up" | "sign-out" | "analyze"
type ConnectionMode = "managed" | "developer" | "unavailable"

interface StudyWindow {
  startMs: number
  endMs: number
}

interface Job {
  id: string
  status: JobStatus
  result: Draft | null
  retryAt: string | null
  attempts: number
}

interface JobReply {
  job: Job | null
  error?: string
}

async function requestJob(courseId: string, lessonId: string, action: Action) {
  const reply = await invoke<JobReply>("cloud_generation", {
    courseId,
    lessonId,
    action,
    ...(action === "create" ? { consent: true } : {}),
  })
  const sessionExpired = (reply.error === "AUTH_REQUIRED" || reply.error === "Sign in to the cloud again to continue.") &&
    await invoke<CloudSession | null>("cloud_session_status") === null
  let localDraft: Draft | null | undefined
  let localDraftError = ""
  if (reply.job?.status === "ready") {
    try {
      localDraft = await readDraft(courseId, lessonId)
    } catch {
      localDraftError = "Could not read the draft saved on this device."
    }
  }
  return { reply, localDraft, localDraftError, sessionExpired }
}

async function readDraft(courseId: string, lessonId: string) {
  const value = await invoke<unknown>("local_generation_draft", { courseId, lessonId })
  if (value === null || isDraft(value)) return value
  throw new Error("Invalid local draft")
}

function isDraft(value: unknown): value is Draft {
  if (!value || typeof value !== "object") return false
  const draft = value as Record<string, unknown>
  return typeof draft.title === "string" && typeof draft.summary === "string" &&
    Array.isArray(draft.objectives) && draft.objectives.every((objective) => typeof objective === "string") &&
    Array.isArray(draft.sections) && draft.sections.every((section) =>
      section && typeof section === "object" && typeof section.heading === "string" &&
      typeof section.body === "string" && Array.isArray(section.evidenceIds) &&
      section.evidenceIds.every((id: unknown) => typeof id === "string"))
}

const statusLabels: Record<JobStatus, string> = {
  queued: "Queued",
  generating: "Generation in progress",
  paused_quota: "Paused for free quota",
  ready: "Draft ready",
  failed: "Generation failed",
  cancelled: "Job cancelled",
}

const jobMessages: Record<JobStatus, string> = {
  queued: "Your job is saved. Start a generation step when you are ready.",
  generating: "A request is in progress or recovering. Refresh its status or resume an interrupted step.",
  paused_quota: "Your checkpoint is saved. Resume when free capacity becomes available.",
  ready: "Use the draft below alongside the original video and its source references.",
  failed: "Review the source evidence before starting a new generation job.",
  cancelled: "You can create another job for this chapter.",
}

const generationErrors = new Map([
  ["AUTH_REQUIRED", "Your cloud session expired. Sign out and sign in again."],
  ["EXPIRED", "Your cloud account expired. Your local draft remains on this device."],
  ["CONFLICT", "The cloud draft state changed. Check the active draft before retrying."],
  ["NOT_FOUND", "The cloud job is unavailable."],
  ["STORAGE_LIMIT", "Your project's free storage limit was reached."],
  ["VALIDATION_FAILED", "This chapter or generated result did not pass validation."],
  ["PROVIDER_UNAVAILABLE", "Gemini is temporarily unavailable. The checkpoint can be resumed."],
  ["GENERATION_DISABLED", "Cloud generation is disabled for this project."],
  ["INTERNAL_ERROR", "The cloud project could not complete this action."],
  ["QUOTA_EXHAUSTED", "Free generation capacity is temporarily exhausted."],
])

const operationLabels: Record<Operation, string> = {
  "sign-up": "Creating your account…",
  analyze: "Analyzing the selected video window…",
  read: "Checking the cloud checkpoint…",
  create: "Saving the cloud checkpoint…",
  step: "Generating the draft…",
  cancel: "Cancelling the job…",
  "sign-in": "Signing in…",
  "sign-out": "Signing out…",
}

export function CloudGeneration(props: CloudGenerationProps) {
  return <LessonGeneration key={`${props.courseId}:${props.lessonId}`} {...props} />
}

function LessonGeneration({ courseId, lessonId, chapterCount, startSeconds, endSeconds, hasCaptions, online, canReplay, onReplay, onDraftSaved, onSynced, beforeSync, onSyncBusy, onOpenDraft }: CloudGenerationProps) {
  const headingId = useId()
  const [session, setSession] = useState<CloudSession | null>()
  const [connectionMode, setConnectionMode] = useState<ConnectionMode>()
  const [authMessage, setAuthMessage] = useState("")
  const [recovery, setRecovery] = useState(0)
  const [statusRefresh, setStatusRefresh] = useState(0)
  const showRecovery = useCallback(() => setRecovery((value) => value + 1), [])
  const [accountBlocked, setAccountBlocked] = useState(false)
  const [deletedAccount, setDeletedAccount] = useState(false)
  const [draft, setDraft] = useState<Draft | null>(null)
  const [draftError, setDraftError] = useState("")
  const [job, setJob] = useState<Job | null>()
  const [operation, setOperation] = useState<Operation | null>(null)
  const [checking, setChecking] = useState(false)
  const [error, setError] = useState("")
  const [consent, setConsent] = useState(false)
  const [clock, setClock] = useState(Date.now)
  const [courseRunning, setCourseRunning] = useState(false)
  const [chunkRunning, setChunkRunning] = useState(false)
  const [chunkProgress, setChunkProgress] = useState<ChapterChunkStatus | null>()
  const [draftRevision, setDraftRevision] = useState(0)
  const [videoWindow, setVideoWindow] = useState<StudyWindow | null>()
  const [videoAvailable, setVideoAvailable] = useState(false)
  const [videoStart, setVideoStart] = useState("")
  const [analysisConsent, setAnalysisConsent] = useState(false)
  const videoStartMs = Math.round((videoStart.trim() ? parseTime(videoStart) : startSeconds) * 1000)
  const chapterEndMs = Math.round(endSeconds * 1000)
  const validVideoStart = Number.isSafeInteger(videoStartMs) && videoStartMs >= Math.round(startSeconds * 1000) && videoStartMs < chapterEndMs
  const hasEvidence = hasCaptions || Boolean(videoWindow)
  const legacyGeneration = chunkProgress === null
  const actionInProgress = useRef<{ id: number; task: Operation } | null>(null)
  const nextActionId = useRef(0)
  const retryMs = job?.retryAt ? Date.parse(job.retryAt) : NaN
  const waiting = Number.isFinite(retryMs) && retryMs > Math.max(clock, Date.now())
  const expireCourseSession = useCallback(() => {
    setSession(null)
    setJob(undefined)
    setChunkProgress(undefined)
    setRecovery(0)
    setError("Sign in to the cloud again to continue.")
  }, [])
  const updateCourseDraft = useCallback(() => {
    onDraftSaved()
    setDraftRevision((value) => value + 1)
  }, [onDraftSaved])

  useEffect(() => {
    let active = true
    void readDraft(courseId, lessonId).then(
      (value) => { if (active) setDraft(value) },
      () => { if (active) setDraftError("Could not read the draft saved on this device.") },
    )
    return () => { active = false }
  }, [courseId, lessonId, draftRevision])

  useEffect(() => {
    let active = true
    void invoke<StudyWindow | null>("local_video_study_window", { courseId, lessonId }).then(
      (result) => { if (active) setVideoWindow(result) },
      () => { if (active) setVideoWindow(null) },
    )
    return () => { active = false }
  }, [courseId, lessonId])

  useEffect(() => {
    if (chunkRunning || courseRunning) return
    let active = true
    void invoke<ChapterChunkStatus | null>("chapter_chunk_status", { courseId, lessonId }).then(
      (value) => { if (active) setChunkProgress(value ?? null) },
      () => { if (active) setChunkProgress(null) },
    )
    return () => { active = false }
  }, [courseId, lessonId, hasCaptions, session, courseRunning, chunkRunning, statusRefresh])

  useEffect(() => {
    if (!session || !online || (hasCaptions && chunkProgress?.source !== "video") || accountBlocked) return
    let active = true
    setVideoAvailable(false)
    void invoke<boolean>("video_study_available").then(
      (value) => { if (active) setVideoAvailable(value) },
      () => { if (active) setVideoAvailable(false) },
    )
    return () => { active = false }
  }, [session, online, hasCaptions, accountBlocked, chunkProgress?.source])

  useEffect(() => {
    let active = true
    void invoke<CloudSession | null>("cloud_session_status").then(
      (value) => { if (active) setSession(value) },
      () => {
        if (!active) return
        setSession(null)
        setError("Could not check the cloud session.")
      },
    )
    void invoke<ConnectionMode>("cloud_connection_mode").then(
      (mode) => { if (active) setConnectionMode(mode) },
      () => { if (active) setConnectionMode("unavailable") },
    )
    return () => { active = false }
  }, [])

  useEffect(() => {
    if (!legacyGeneration || !session || accountBlocked || !online || !hasEvidence || courseRunning || actionInProgress.current) {
      setChecking(false)
      return
    }
    let active = true
    setChecking(true)
    void requestJob(courseId, lessonId, "read").then(
      ({ reply, localDraft, localDraftError, sessionExpired }) => {
        if (!active) return
        setJob(reply.error && !reply.job ? undefined : reply.job)
        setError(reply.error ? generationErrorMessage(reply.error) : "")
        if (sessionExpired) setSession(null)
        if (localDraft !== undefined) setDraft(localDraft)
        if (localDraft) onDraftSaved()
        if (localDraft !== undefined || localDraftError) setDraftError(localDraftError)
      },
      (issue) => {
        if (active) setError(generationErrorMessage(issue))
      },
    ).finally(() => {
      if (active) setChecking(false)
    })
    return () => { active = false }
  }, [courseId, lessonId, session, accountBlocked, online, hasEvidence, legacyGeneration, courseRunning, onDraftSaved, statusRefresh])

  useEffect(() => {
    if (!Number.isFinite(retryMs) || retryMs <= Date.now()) return
    const delay = Math.min(retryMs - Date.now() + 100, 2 ** 31 - 1)
    const timer = window.setTimeout(() => setClock(Date.now()), delay)
    return () => window.clearTimeout(timer)
  }, [clock, retryMs])

  async function run<T>(task: Operation, perform: () => Promise<T>, apply: (result: T) => void, failure: (issue: unknown) => string) {
    const current = actionInProgress.current
    const interrupting = task === "cancel" && current?.task === "step"
    if ((current && !interrupting) || checking || courseRunning || chunkRunning) return
    const id = ++nextActionId.current
    actionInProgress.current = { id, task }
    setOperation(task)
    setError("")
    try {
      const result = await perform()
      if (actionInProgress.current?.id === id) apply(result)
    } catch (issue) {
      if (actionInProgress.current?.id === id) setError(failure(issue))
    } finally {
      if (actionInProgress.current?.id === id) {
        actionInProgress.current = null
        setOperation(null)
      }
    }
  }

  async function signIn(event: FormEvent<HTMLFormElement>, createAccount: boolean): Promise<boolean> {
    event.preventDefault()
    setAuthMessage("")
    const form = event.currentTarget
    const data = new FormData(form)
    const input = {
      projectUrl: String(data.get("projectUrl") ?? "").trim(),
      publishableKey: String(data.get("publishableKey") ?? "").trim(),
      email: String(data.get("email") ?? "").trim(),
      password: String(data.get("password") ?? ""),
    }
    const passwordField = form.elements.namedItem("password")
    if (passwordField instanceof HTMLInputElement) passwordField.value = ""
    data.delete("password")
    if (createAccount) {
      let sent = false
      await run("sign-up", () => invoke("cloud_sign_up_managed", { email: input.email, password: input.password }),
        () => { sent = true; setAuthMessage("Check your email to confirm your account, then sign in.") },
        (issue) => describeError(issue, "Could not create an account. Try again later."))
      return sent
    }
    await run("sign-in", async () => {
      if (connectionMode === "managed") {
        return invoke<CloudSession>("cloud_sign_in_managed", { email: input.email, password: input.password })
      }
      await invoke("cloud_sign_in", { input })
      const connected = await invoke<CloudSession | null>("cloud_session_status")
      if (!connected) throw new Error("No session")
      return connected
    }, (connected) => {
      setJob(undefined)
      setChunkProgress(undefined)
      setAccountBlocked(false)
      setDeletedAccount(false)
      setRecovery(0)
      setSession(connected)
    }, (issue) => describeError(issue, "Could not sign in. Check your account details."))
    return false
  }

  function signOut() {
    void run("sign-out", () => invoke("cloud_sign_out"), () => {
      setSession(null)
      setJob(undefined)
      setChunkProgress(undefined)
      setConsent(false)
      setAccountBlocked(false)
      setRecovery(0)
    }, () => "Could not sign out of this device.")
  }

  function send(action: Action) {
    if (!session || accountBlocked || !online || !hasEvidence || (action === "create" && !consent) || (action === "step" && waiting)) return
    void run(action, () => requestJob(courseId, lessonId, action), ({ reply, localDraft, localDraftError, sessionExpired }) => {
      if (!reply.error || reply.job) setJob(reply.job)
      if (reply.error) setError(generationErrorMessage(reply.error))
      if (reply.error === "CONFLICT") showRecovery()
      if (sessionExpired) {
        setSession(null)
        setJob(undefined)
        setConsent(false)
      }
      if (action === "create" && reply.job && !reply.error) setConsent(false)
      if (localDraft !== undefined) setDraft(localDraft)
      if (localDraft) onDraftSaved()
      if (localDraft !== undefined || localDraftError) setDraftError(localDraftError)
    }, generationErrorMessage)
  }

  function analyzeVideo() {
    if (!session || !online || accountBlocked || !videoAvailable || !validVideoStart || !analysisConsent) return
    setAnalysisConsent(false)
    void run("analyze", () => invoke<StudyWindow>("analyze_video_study_window", {
      courseId, lessonId, startMs: videoStartMs, consent: true,
    }), (window) => {
      setVideoWindow(window)
      // Refresh after the analyzer releases its foreground action guard.
      setStatusRefresh((value) => value + 1)
    }, (issue) => describeError(issue, "Could not analyze this video window."))
  }

  const canCreate = job === null || job?.status === "failed" || job?.status === "cancelled"
  const active = job?.status === "queued" || job?.status === "generating" || job?.status === "paused_quota"
  const lessonBusy = operation !== null || checking
  const busy = lessonBusy || courseRunning || chunkRunning
  const captionChunks = chunkProgress?.source ? chunkProgress.source === "captions" : hasCaptions
  const returnedDraft = legacyGeneration && job?.status === "ready" ? job.result : null
  const displayedDraft = draft ?? (isDraft(returnedDraft) ? returnedDraft : null)

  return (
    <section className="cloud-generation panel" aria-labelledby={headingId}>
      <header className="cloud-heading">
        <h2 id={headingId}><Cloud size={20} aria-hidden /> {hasCaptions ? "Cloud lesson draft" : "Cloud study tools"}</h2>
        {online && session && legacyGeneration && job && <span className="cloud-status">{statusLabels[job.status]}</span>}
        {chunkProgress?.status === "ready" && <span className="cloud-status">{draft ? "Draft ready" : "Segments processed"}</span>}
      </header>
      <div className="cloud-messages">
        {!online && <p>Cloud generation is paused while offline. Saved drafts are available on this device.</p>}
        {!hasCaptions && !videoAvailable && !videoWindow && <p>Video study drafts are a preview for approved accounts. You can also import authorized captions.</p>}
        {online && session === undefined && <p role="status">Checking cloud sign-in…</p>}
        {checking && <p role="status">{operationLabels.read}</p>}
        {deletedAccount && <p role="status">Cloud deletion requested. Your local study material is still available.</p>}
        {authMessage && <p role="status">{authMessage}</p>}
        {operation && <p role="status">{operationLabels[operation]}</p>}
        {error && <p className="error-message" role="alert">{error}</p>}
      </div>

      {online && session === null && connectionMode === "unavailable" && (
        <p className="field-hint">Online features are unavailable in this build. You can create a course and study on this device.</p>
      )}
      {online && session === null && (connectionMode === "managed" || connectionMode === "developer") && (
        <CloudSignIn busy={busy} mode={connectionMode} onSubmit={signIn} />
      )}
      {session && (
        <>
          <div className="cloud-account">
            <span>Signed in as <strong>{session.email}</strong>{connectionMode === "developer" && <><br />{session.projectUrl}</>}</span>
            <Button variant="ghost" disabled={busy} onClick={signOut}><LogOut size={16} aria-hidden /> Sign out</Button>
          </div>
          <CloudAccount key={`${session.projectUrl}:${session.email}`} online={online} disabled={busy}
            onBlocked={setAccountBlocked} onDeleted={() => {
              setSession(null)
              setJob(undefined)
              setChunkProgress(undefined)
              setConsent(false)
              setAccountBlocked(false)
              setRecovery(0)
              setDeletedAccount(true)
            }} />
          {!accountBlocked && <CloudSync key={`sync:${session.projectUrl}:${session.email}`}
            email={session.email} online={online} disabled={busy} onChanged={onSynced} beforeSync={beforeSync} onBusy={onSyncBusy} />}
        </>
      )}

      {online && session && !accountBlocked && recovery > 0 && (
        <ActiveDraftRecovery revision={recovery} onOpen={onOpenDraft} onCleared={() => {
          setError("")
          setStatusRefresh((value) => value + 1)
        }} />
      )}

      {chunkProgress && <ChapterDrafting courseId={courseId} lessonId={lessonId} progress={chunkProgress}
        hasCaptions={captionChunks} available={online && Boolean(session) && !accountBlocked && (captionChunks || videoAvailable)}
        disabled={lessonBusy || courseRunning} onStatus={setChunkProgress} onRunningChange={setChunkRunning}
        onDraftSaved={updateCourseDraft} onSessionExpired={expireCourseSession} onConflict={showRecovery} />}

      {legacyGeneration && !hasCaptions && videoWindow && <p role="status">AI-derived evidence saved for {formatTime(videoWindow.startMs / 1000)}–{formatTime(videoWindow.endMs / 1000)}.</p>}
      {legacyGeneration && online && !hasCaptions && session && !accountBlocked && videoAvailable && videoWindow === null && (
        <div className="cloud-checkpoint">
          <p>Analyze up to two minutes of this chapter to prepare evidence for a lesson draft and quiz.</p>
          {endSeconds - startSeconds > 120 && (
            <label>Video window start<input type="text" value={videoStart} disabled={busy}
              placeholder={formatTime(startSeconds)} aria-invalid={!validVideoStart}
              onChange={(event) => { setVideoStart(event.target.value); setAnalysisConsent(false) }} /></label>
          )}
          {validVideoStart ? <p className="field-hint">{formatTime(videoStartMs / 1000)}–{formatTime(Math.min(videoStartMs + 120000, chapterEndMs) / 1000)}</p> : <p>Enter a time within this chapter.</p>}
          <label className="cloud-consent">
            <input type="checkbox" checked={analysisConsent} disabled={busy} onChange={(event) => setAnalysisConsent(event.target.checked)} />
            <span>I have permission to send this public video window to Google Gemini and save the resulting evidence. Google may use the input and response to improve its products.</span>
          </label>
          <Button onClick={analyzeVideo} disabled={!analysisConsent || !validVideoStart || busy}>Analyze video window</Button>
        </div>
      )}
      {legacyGeneration && online && hasEvidence && session && !accountBlocked && (
        <div className="cloud-checkpoint">
          {job && (
            <div className="cloud-job-summary" aria-live="polite">
              <p>{jobMessages[job.status]}</p>
              {job.attempts > 0 && <p>{job.attempts} {job.attempts === 1 ? "attempt" : "attempts"}</p>}
              {waiting && <p>Retry available at <time dateTime={job.retryAt ?? undefined}>{new Date(retryMs).toLocaleString()}</time>.</p>}
            </div>
          )}
          {canCreate && (
            <label className="cloud-consent">
              <input type="checkbox" checked={consent} disabled={busy} onChange={(event) => setConsent(event.target.checked)} />
              <span>{videoWindow
                ? "I have permission to store the source details and the evidence prepared for this draft in Supabase and send the evidence to Google Gemini. Google may use the evidence and its response to improve products. Only share material without personal, sensitive, or confidential information."
                : "I have permission to store this chapter's source details and captions in Supabase and send its captions to Google Gemini. Google may use the captions and its response to improve products. Only use captions that contain no personal, sensitive, or confidential information."}</span>
            </label>
          )}
          <div className="cloud-actions">
            {canCreate && <Button disabled={busy || !consent} onClick={() => send("create")}>Queue draft</Button>}
            {active && (
              <Button disabled={busy || waiting} onClick={() => send("step")}>
                {job.attempts > 0 || job.status !== "queued" ? "Resume generation" : "Generate draft"}
              </Button>
            )}
            <Button variant="secondary" disabled={busy} onClick={() => send("read")}><RefreshCw size={16} aria-hidden /> Refresh status</Button>
            {active && <Button variant="danger" disabled={busy && operation !== "step"} onClick={() => send("cancel")}>Cancel job</Button>}
          </div>
        </div>
      )}

      {online && hasCaptions && session && !accountBlocked && chapterCount > 1 && (
        <CourseDrafting courseId={courseId} lessonStatus={legacyGeneration ? job?.status : undefined} disabled={lessonBusy || chunkRunning} onRunningChange={setCourseRunning}
          onDraftSaved={updateCourseDraft} onSessionExpired={expireCourseSession} onConflict={showRecovery} refresh={statusRefresh} />
      )}

      {draftError && <p className="error-message" role="alert">{draftError}</p>}
      {returnedDraft && !displayedDraft && <p className="error-message" role="alert">The cloud draft could not be displayed. Refresh the job status to try again.</p>}
      {displayedDraft && <GeneratedDraft courseId={courseId} lessonId={lessonId} draft={displayedDraft}
        saved={draft !== null} canReplay={canReplay} onReplay={onReplay} />}
      {session && !accountBlocked && (
        <LessonTutor key={`${session.projectUrl}:${session.email}:${hasCaptions}`} courseId={courseId} lessonId={lessonId}
          hasCaptions={hasCaptions} startSeconds={startSeconds} endSeconds={endSeconds}
          online={online} canReplay={canReplay} onReplay={onReplay} />
      )}
    </section>
  )
}

function generationErrorMessage(issue: unknown) {
  const original = describeError(issue, "Could not reach the cloud generation service.")
  return generationErrors.get(original) ?? original
}

function CloudSignIn({ busy, mode, onSubmit }: {
  busy: boolean
  mode: "managed" | "developer"
  onSubmit: (event: FormEvent<HTMLFormElement>, createAccount: boolean) => Promise<boolean>
}) {
  const [createAccount, setCreateAccount] = useState(false)
  const developer = mode === "developer"
  return (
    <details className="cloud-setup">
      <summary>{developer ? "Connect a Supabase Free project" : "Sign in or create an account"}</summary>
      <form className="cloud-form" onSubmit={(event) => void onSubmit(event, !developer && createAccount).then((created) => { if (created) setCreateAccount(false) })}>
        <fieldset disabled={busy}>
          {developer && <>
            <label>Project URL
              <input name="projectUrl" type="url" placeholder="https://your-project.supabase.co" maxLength={256} spellCheck={false} required />
            </label>
            <label>Publishable key
              <input name="publishableKey" placeholder="sb_publishable_…" autoCapitalize="none" spellCheck={false} maxLength={255} required />
            </label>
          </>}
          <label>Account email
            <input name="email" type="email" autoComplete="username" maxLength={254} spellCheck={false} required />
          </label>
          <label>Account password
            <input name="password" type="password" autoComplete={createAccount ? "new-password" : "current-password"} maxLength={1_024} required />
          </label>
          <div className="cloud-actions">
            <Button type="submit">{createAccount ? "Send confirmation email" : "Sign in"}</Button>
            {!developer && <Button variant="ghost" onClick={() => setCreateAccount(!createAccount)}>{createAccount ? "Back to sign in" : "Create account"}</Button>}
          </div>
        </fieldset>
      </form>
    </details>
  )
}

function GeneratedDraft({ courseId, lessonId, draft, saved, canReplay, onReplay }: {
  courseId: string
  lessonId: string
  draft: Draft
  saved: boolean
} & Pick<CloudGenerationProps, "canReplay" | "onReplay">) {
  const ids = useMemo(() => [...new Set(draft.sections.flatMap((section) => section.evidenceIds))], [draft])
  const references = useLessonCitations(courseId, lessonId, ids)
  return (
    <article className="generated-draft">
      <header>
        <h3>{draft.title}</h3>
        <p>{saved ? "AI-generated draft saved on this device" : "AI-generated draft"}</p>
      </header>
      <p>{draft.summary}</p>
      <section>
        <h4>Learning objectives</h4>
        <ul className="draft-objectives">
          {draft.objectives.map((objective, index) => <li key={index}>{objective}</li>)}
        </ul>
      </section>
      {draft.sections.map(({ heading, body, evidenceIds }, index) => (
        <section key={index}>
          <h4>{heading}</h4>
          <p>{body}</p>
          <CaptionReferences evidenceIds={evidenceIds} citations={references?.citations}
            canReplay={canReplay} onReplay={onReplay} />
        </section>
      ))}
      {references?.incomplete && <p>Some source references could not be opened.</p>}
    </article>
  )
}
