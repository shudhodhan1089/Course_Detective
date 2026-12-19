import { useEffect, useId, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button } from "../components/ui"
import { describeError } from "../stores/library"

interface AccountActivity {
  status: "active" | "expiring" | "expired" | "deletion_pending"
  expiresAt: string | null
}

export function CloudAccount({ online, disabled, onBlocked, onDeleted }: {
  online: boolean
  disabled: boolean
  onBlocked: (blocked: boolean) => void
  onDeleted: () => void
}) {
  const [activity, setActivity] = useState<AccountActivity | null>()
  const [error, setError] = useState("")
  const [working, setWorking] = useState(false)
  const locked = useRef(false)
  const dialog = useRef<HTMLDialogElement>(null)
  const dialogTitle = useId()
  const blocked = activity?.status === "expired" || activity?.status === "deletion_pending"

  useEffect(() => {
    onBlocked(blocked)
  }, [blocked, onBlocked])

  useEffect(() => {
    if (!online) return
    let active = true
    void invoke<AccountActivity | null>("cloud_account_activity", { touch: false }).then(
      (result) => { if (active && !locked.current) setActivity(result) },
      () => { if (active && !locked.current) setActivity(undefined) },
    )
    return () => { active = false }
  }, [online])

  async function run(action: () => Promise<void>) {
    if (!online || disabled || locked.current) return
    locked.current = true
    setWorking(true)
    setError("")
    try {
      await action()
    } catch (issue) {
      setError(describeError(issue, "The cloud account request could not be completed."))
    } finally {
      locked.current = false
      setWorking(false)
    }
  }

  if (!activity) return null
  const expires = activity.expiresAt ? new Date(activity.expiresAt) : null
  return (
    <div className="cloud-retention">
      {activity.status === "expiring" && (
        <p role="status">
          Your cloud account is nearing 30 days of inactivity.
          {expires && Number.isFinite(expires.getTime()) && <> It expires on <time dateTime={activity.expiresAt ?? undefined}>{expires.toLocaleDateString()}</time>.</>}
        </p>
      )}
      {blocked && <p role="status">This cloud account has expired or is pending deletion. Your downloaded study material is available on this device.</p>}
      {error && <p className="error-message" role="alert">{error}</p>}
      <div className="cloud-actions">
        {activity.status === "expiring" && (
          <Button variant="secondary" disabled={disabled || working || !online} onClick={() => void run(async () => {
            setActivity(await invoke<AccountActivity | null>("cloud_account_activity", { touch: true }))
          })}>Keep cloud account active</Button>
        )}
        {!blocked && <Button variant="ghost" disabled={disabled || working || !online} onClick={() => dialog.current?.showModal()}>Delete cloud account</Button>}
      </div>
      <dialog ref={dialog} className="confirm-dialog panel" aria-labelledby={dialogTitle}>
        <h2 id={dialogTitle}>Delete this cloud account?</h2>
        <p>This schedules permanent deletion of your cloud sign-in and saved cloud drafts. Your local courses, drafts, notes and progress will stay available.</p>
        <div className="dialog-actions">
          <Button autoFocus variant="secondary" onClick={() => dialog.current?.close()}>Cancel</Button>
          <Button variant="danger" disabled={disabled || working || !online} onClick={() => {
            dialog.current?.close()
            void run(async () => {
              await invoke("cloud_delete_account", { confirmed: true })
              onDeleted()
            })
          }}>Delete cloud account</Button>
        </div>
      </dialog>
    </div>
  )
}
