import { useEffect, useId, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button } from "../components/ui"
import { describeError } from "../stores/library"

interface DraftLocation {
  courseId: string
  lessonId: string
  courseTitle: string
  lessonTitle: string
}

interface ActiveDraft {
  id: string
  status: "queued" | "generating" | "paused_quota"
  retryAt: string | null
  location: DraftLocation | null
}

export function ActiveDraftRecovery({ revision, onOpen, onCleared }: {
  revision: number
  onOpen: (courseId: string, lessonId: string) => void
  onCleared: () => void
}) {
  const [draft, setDraft] = useState<ActiveDraft | null>()
  const [error, setError] = useState("")
  const [working, setWorking] = useState(false)
  const [retry, setRetry] = useState(0)
  const pending = useRef(false)
  const dialog = useRef<HTMLDialogElement>(null)
  const dialogId = useId()

  useEffect(() => {
    let active = true
    void invoke<ActiveDraft | null>("cloud_active_draft").then(
      (result) => { if (active) setDraft(result) },
      (issue) => { if (active) setError(describeError(issue, "Could not look up the active draft.")) },
    )
    return () => { active = false }
  }, [revision, retry])

  function refresh() {
    setDraft(undefined)
    setError("")
    setRetry((value) => value + 1)
  }

  async function cancel() {
    if (!draft || pending.current) return
    pending.current = true
    dialog.current?.close()
    setWorking(true)
    setError("")
    try {
      await invoke("cloud_cancel_active_draft", { jobId: draft.id, confirmed: true })
      setDraft(null)
      onCleared()
    } catch (issue) {
      setError(describeError(issue, "Could not cancel the draft."))
    } finally {
      pending.current = false
      setWorking(false)
    }
  }

  const location = draft?.location
  return (
    <div className="cloud-recovery" aria-label="Recover a draft">
      {error && <p className="error-message" role="alert">{error}</p>}
      {draft === undefined && !error && <p role="status">Looking for the active draft…</p>}
      {draft === null && <p role="status">No draft is currently active. Refresh this chapter and try again.</p>}
      {draft && (
        <>
          <p>{location ? <>Active draft for <strong>{location.courseTitle} · {location.lessonTitle}</strong>.</> : "There is an unfinished draft for your account. Its course is unavailable in this library."}</p>
          {draft.retryAt && <p>Retry available at <time dateTime={draft.retryAt}>{new Date(draft.retryAt).toLocaleString()}</time>.</p>}
          <div className="cloud-actions">
            {location && <Button variant="secondary" disabled={working} onClick={() => onOpen(location.courseId, location.lessonId)}>Open draft’s chapter</Button>}
            <Button variant="ghost" disabled={working} onClick={() => dialog.current?.showModal()}>Cancel active draft</Button>
          </div>
        </>
      )}
      {error && <Button variant="secondary" disabled={working} onClick={refresh}>Check again</Button>}
      <dialog className="confirm-dialog panel" ref={dialog} aria-labelledby={dialogId}>
        <h3 id={dialogId}>Cancel the active draft?</h3>
        <p>This ends the active generation job. Your course and saved learning material stay in your library.</p>
        <div className="dialog-actions">
          <Button variant="secondary" autoFocus onClick={() => dialog.current?.close()}>Keep draft</Button>
          <Button variant="danger" disabled={working} onClick={() => void cancel()}>Cancel draft</Button>
        </div>
      </dialog>
    </div>
  )
}
