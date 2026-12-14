import { useCallback, useEffect, useId, useRef, useState } from "react"
import type { FormEvent } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Cloud, LogOut, RefreshCw } from "lucide-react"
import { Button, formatTime } from "../components/ui"
import { describeError } from "../stores/library"
import { CourseDrafting } from "./course-drafting"
import "../theme/cloud-generation.css"

interface CloudGenerationProps {
  courseId: string
  lessonId: string
  chapterCount: number
  hasCaptions: boolean
  online: boolean
  canReplay: boolean
  onReplay: (startSeconds: number, endSeconds: number) => void
  onDraftSaved: () => void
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

interface Citation {
  id: string
  startMs: number
  endMs: number
  text: string
}

type JobStatus = "queued" | "generating" | "paused_quota" | "ready" | "failed" | "cancelled"
type Action = "read" | "create" | "step" | "cancel"
type Operation = Action | "sign-in" | "sign-out"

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
  ready: "Use the draft below alongside the original video and transcript.",
  failed: "Review the captions before starting a new generation job.",
  cancelled: "You can create another job for this chapter.",
}

const generationErrors = new Map([
  ["AUTH_REQUIRED", "Your cloud session expired. Sign out and sign in again."],
  ["EXPIRED", "Your cloud account expired. Your local draft remains on this device."],
  ["CONFLICT", "A generation job is already active. Finish or cancel it before creating another."],
  ["NOT_FOUND", "The cloud job is unavailable."],
  ["STORAGE_LIMIT", "Your project's free storage limit was reached."],
  ["VALIDATION_FAILED", "This chapter or generated result did not pass validation."],
  ["PROVIDER_UNAVAILABLE", "Gemini is temporarily unavailable. The checkpoint can be resumed."],
  ["GENERATION_DISABLED", "Cloud generation is disabled for this project."],
  ["INTERNAL_ERROR", "The cloud project could not complete this action."],
  ["QUOTA_EXHAUSTED", "Free generation capacity is temporarily exhausted."],
])

const operationLabels: Record<Operation, string> = {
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

function LessonGeneration({ courseId, lessonId, chapterCount, hasCaptions, online, canReplay, onReplay, onDraftSaved }: CloudGenerationProps) {
  const headingId = useId()
  const [session, setSession] = useState<CloudSession | null>()
  const [draft, setDraft] = useState<Draft | null>(null)
  const [draftError, setDraftError] = useState("")
  const [job, setJob] = useState<Job | null>()
  const [operation, setOperation] = useState<Operation | null>(null)
  const [checking, setChecking] = useState(false)
  const [error, setError] = useState("")
  const [consent, setConsent] = useState(false)
  const [clock, setClock] = useState(Date.now)
  const [courseRunning, setCourseRunning] = useState(false)
  const [draftRevision, setDraftRevision] = useState(0)
  const actionInProgress = useRef<{ id: number; task: Operation } | null>(null)
  const nextActionId = useRef(0)
  const retryMs = job?.retryAt ? Date.parse(job.retryAt) : NaN
  const waiting = Number.isFinite(retryMs) && retryMs > Math.max(clock, Date.now())
  const expireCourseSession = useCallback(() => {
    setSession(null)
    setJob(undefined)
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
    void invoke<CloudSession | null>("cloud_session_status").then(
      (value) => { if (active) setSession(value) },
      () => {
        if (!active) return
        setSession(null)
        setError("Could not check the cloud session.")
      },
    )
    return () => { active = false }
  }, [])

  useEffect(() => {
    if (!session || !online || !hasCaptions || courseRunning || actionInProgress.current) {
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
  }, [courseId, lessonId, session, online, hasCaptions, courseRunning, onDraftSaved])

  useEffect(() => {
    if (!Number.isFinite(retryMs) || retryMs <= Date.now()) return
    const delay = Math.min(retryMs - Date.now() + 100, 2 ** 31 - 1)
    const timer = window.setTimeout(() => setClock(Date.now()), delay)
    return () => window.clearTimeout(timer)
  }, [clock, retryMs])

  async function run<T>(task: Operation, perform: () => Promise<T>, apply: (result: T) => void, failure: (issue: unknown) => string) {
    const current = actionInProgress.current
    const interrupting = task === "cancel" && current?.task === "step"
    if ((current && !interrupting) || checking || courseRunning) return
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

  async function signIn(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const form = event.currentTarget
    const data = new FormData(form)
    const input = {
      projectUrl: String(data.get("projectUrl") ?? "").trim(),
      publishableKey: String(data.get("publishableKey") ?? "").trim(),
      email: String(data.get("email") ?? "").trim(),
      password: String(data.get("password") ?? ""),
    }
    for (const name of ["email", "password"]) {
      const field = form.elements.namedItem(name)
      if (field instanceof HTMLInputElement) field.value = ""
      data.delete(name)
    }
    await run("sign-in", async () => {
      await invoke("cloud_sign_in", { input })
      const connected = await invoke<CloudSession | null>("cloud_session_status")
      if (!connected) throw new Error("No session")
      return connected
    }, (connected) => {
      setJob(undefined)
      setSession(connected)
    }, () => "Could not sign in. Check the free project URL, publishable key and account credentials.")
  }

  function signOut() {
    void run("sign-out", () => invoke("cloud_sign_out"), () => {
      setSession(null)
      setJob(undefined)
      setConsent(false)
    }, () => "Could not sign out of this device.")
  }

  function send(action: Action) {
    if (!session || !online || !hasCaptions || (action === "create" && !consent) || (action === "step" && waiting)) return
    void run(action, () => requestJob(courseId, lessonId, action), ({ reply, localDraft, localDraftError, sessionExpired }) => {
      if (!reply.error || reply.job) setJob(reply.job)
      if (reply.error) setError(generationErrorMessage(reply.error))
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

  const canCreate = job === null || job?.status === "failed" || job?.status === "cancelled"
  const active = job?.status === "queued" || job?.status === "generating" || job?.status === "paused_quota"
  const lessonBusy = operation !== null || checking
  const busy = lessonBusy || courseRunning
  const returnedDraft = job?.status === "ready" ? job.result : null
  const displayedDraft = draft ?? (isDraft(returnedDraft) ? returnedDraft : null)

  return (
    <section className="cloud-generation panel" aria-labelledby={headingId}>
      <header className="cloud-heading">
        <h2 id={headingId}><Cloud size={20} aria-hidden /> Cloud lesson draft</h2>
        {online && session && job && <span className="cloud-status">{statusLabels[job.status]}</span>}
      </header>
      <div className="cloud-messages">
        {!online && <p>Cloud generation is paused while offline. Saved drafts are available on this device.</p>}
        {!hasCaptions && <p>Generation requires an authorized caption file for this course.</p>}
        {online && hasCaptions && session === undefined && <p role="status">Checking cloud sign-in…</p>}
        {checking && <p role="status">{operationLabels.read}</p>}
        {operation && <p role="status">{operationLabels[operation]}</p>}
        {error && <p className="error-message" role="alert">{error}</p>}
      </div>

      {online && hasCaptions && session === null && <CloudSignIn busy={busy} onSubmit={signIn} />}
      {session && (
        <div className="cloud-account">
          <span>Signed in as <strong>{session.email}</strong><br />{session.projectUrl}</span>
          <Button variant="ghost" disabled={busy} onClick={signOut}><LogOut size={16} aria-hidden /> Sign out</Button>
        </div>
      )}

      {online && hasCaptions && session && (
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
              <span>I have permission to store this chapter's source details and captions in Supabase and send its captions to Google Gemini. Google may use the captions and its response to improve products. Only use captions that contain no personal, sensitive, or confidential information.</span>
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

      {online && hasCaptions && session && chapterCount > 1 && (
        <CourseDrafting courseId={courseId} lessonStatus={job?.status} disabled={lessonBusy} onRunningChange={setCourseRunning}
          onDraftSaved={updateCourseDraft} onSessionExpired={expireCourseSession} />
      )}

      {draftError && <p className="error-message" role="alert">{draftError}</p>}
      {returnedDraft && !displayedDraft && <p className="error-message" role="alert">The cloud draft could not be displayed. Refresh the job status to try again.</p>}
      {displayedDraft && <GeneratedDraft courseId={courseId} lessonId={lessonId} draft={displayedDraft}
        saved={draft !== null} canReplay={canReplay} onReplay={onReplay} />}
    </section>
  )
}

function generationErrorMessage(issue: unknown) {
  const original = describeError(issue, "Could not reach the cloud generation service.")
  return generationErrors.get(original) ?? original
}

function CloudSignIn({ busy, onSubmit }: {
  busy: boolean
  onSubmit: (event: FormEvent<HTMLFormElement>) => Promise<void>
}) {
  return (
    <details className="cloud-setup">
      <summary>Connect a Supabase Free project</summary>
      <form className="cloud-form" autoComplete="off" onSubmit={(event) => void onSubmit(event)}>
        <p>Use the project URL, publishable key and an existing account for this project.</p>
        <fieldset disabled={busy}>
          <label>Project URL
            <input name="projectUrl" type="url" placeholder="https://your-project.supabase.co" maxLength={256} spellCheck={false} required />
          </label>
          <label>Publishable key
            <input name="publishableKey" placeholder="sb_publishable_…" autoCapitalize="none" spellCheck={false} maxLength={255} required />
          </label>
          <label>Account email
            <input name="email" type="email" maxLength={254} spellCheck={false} required />
          </label>
          <label>Account password
            <input name="password" type="password" autoComplete="off" maxLength={1_024} required />
          </label>
          <Button type="submit">Sign in</Button>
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
  const [loaded, setLoaded] = useState<{ draft: Draft; citations: Map<string, Citation>; incomplete: boolean }>()

  useEffect(() => {
    let active = true
    const evidenceIds = [...new Set(draft.sections.flatMap((section) => section.evidenceIds))]
    void invoke<Citation[]>("local_draft_citations", { courseId, lessonId, evidenceIds }).then(
      (result) => {
        if (!active) return
        const citations = new Map(result.map((item) => [item.id, item]))
        setLoaded({ draft, citations, incomplete: evidenceIds.some((id) => !citations.has(id)) })
      },
      () => { if (active) setLoaded({ draft, citations: new Map(), incomplete: true }) },
    )
    return () => { active = false }
  }, [courseId, lessonId, draft])

  const references = loaded?.draft === draft ? loaded : undefined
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
      {draft.sections.map(({ heading, body, evidenceIds }, index) => {
        const captions = evidenceIds.flatMap((id) => {
          const caption = references?.citations.get(id)
          return caption ? [caption] : []
        })
        return (
          <section key={index}>
            <h4>{heading}</h4>
            <p>{body}</p>
            {captions.length > 0 && (
              <ul className="draft-evidence" aria-label="Referenced captions">
                {captions.map(({ id, startMs, endMs, text }) => {
                  const start = formatTime(startMs / 1000)
                  const end = formatTime(endMs / 1000)
                  return (
                    <li key={id}>
                      <details>
                        <summary>{start === end ? start : `${start}–${end}`}</summary>
                        <blockquote>{text}</blockquote>
                        <Button variant="secondary" disabled={!canReplay} onClick={() => onReplay(startMs / 1000, endMs / 1000)}>
                          Replay caption
                        </Button>
                      </details>
                    </li>
                  )
                })}
              </ul>
            )}
          </section>
        )
      })}
      {references?.incomplete && <p>Some caption references could not be opened.</p>}
    </article>
  )
}
