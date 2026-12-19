import { useEffect, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button } from "../components/ui"
import { describeError } from "../stores/library"

interface SyncState {
  pending: number
  unmatched: number
  supersededResets: number
}

interface SyncReport {
  state: SyncState
  moreToDownload: boolean
}

export function CloudSync({ online, email, disabled, onChanged, beforeSync, onBusy }: {
  online: boolean
  email: string
  disabled: boolean
  onChanged: () => Promise<void>
  beforeSync: () => Promise<void>
  onBusy: (busy: boolean) => void
}) {
  const [open, setOpen] = useState(false)
  const [state, setState] = useState<SyncState | null>()
  const [busy, setBusy] = useState(false)
  const [consent, setConsent] = useState(false)
  const [notice, setNotice] = useState("")
  const [error, setError] = useState("")
  const lock = useRef(false)

  useEffect(() => {
    if (!open) return
    let active = true
    void invoke<SyncState | null>("cloud_sync_status").then(
      (value) => { if (active && !lock.current) { setState(value); setError("") } },
      (issue) => { if (active && !lock.current) setError(describeError(issue, "Could not read sync status.")) },
    )
    return () => { active = false }
  }, [open])

  async function perform(action: "enable" | "sync" | "disable") {
    if (lock.current || disabled || (action !== "disable" && !online)) return
    lock.current = true
    setBusy(true)
    onBusy(true)
    setError("")
    setNotice("")
    let started = false
    try {
      if (action === "disable") {
        await invoke("cloud_sync_disable")
        setState(null)
        setConsent(false)
        setNotice("Sync paused on this device.")
        return
      }
      await beforeSync()
      started = true
      const report = await invoke<SyncReport>("cloud_sync_run", { enable: action === "enable", consent })
      setState(report.state)
      setConsent(false)
      setNotice(report.state.pending || report.moreToDownload ? "More changes are ready. Sync again to continue." : "Sync complete.")
    } catch (issue) {
      setError(describeError(issue, "Sync could not finish. Try again when connected."))
      try { setState(await invoke<SyncState | null>("cloud_sync_status")) } catch { /* Keep the last known state. */ }
    } finally {
      try {
        if (started) await onChanged()
      } finally {
        onBusy(false)
        lock.current = false
        setBusy(false)
      }
    }
  }

  return (
    <details className="cloud-sync" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>Cloud sync</summary>
      {notice && <p role="status">{notice}</p>}
      {error && <p className="error-message" role="alert">{error}</p>}
      {!online && <p>Reconnect to sync. Your local notes and progress are available offline.</p>}
      {state === undefined && open && !error && <p role="status">Checking sync settings…</p>}
      {state === null && (
        <>
          <label className="cloud-consent">
            <input type="checkbox" checked={consent} disabled={busy} onChange={(event) => setConsent(event.target.checked)} />
            <span>Allow this device to sync learning notes and chapter completion with {email}. This also lets you restore those records from this device after switching to a new cloud account.</span>
          </label>
          <Button variant="secondary" disabled={!online || disabled || busy || !consent} onClick={() => void perform("enable")}>
            Enable sync and upload local changes
          </Button>
        </>
      )}
      {state && (
        <>
          {state.pending > 0 && <p>{state.pending} local {state.pending === 1 ? "change" : "changes"} queued.</p>}
          {state.unmatched > 0 && <p>{state.unmatched} cloud {state.unmatched === 1 ? "record needs" : "records need"} their matching course on this device.</p>}
          {state.supersededResets > 0 && <p>Newer cloud progress superseded {state.supersededResets} older {state.supersededResets === 1 ? "completion reset" : "completion resets"}.</p>}
          <div className="cloud-actions">
            <Button variant="secondary" disabled={!online || disabled || busy} onClick={() => void perform("sync")}>Sync now</Button>
            <Button variant="ghost" disabled={disabled || busy} onClick={() => void perform("disable")}>Pause sync on this device</Button>
          </div>
        </>
      )}
      {busy && <p role="status">Syncing notes and progress…</p>}
    </details>
  )
}
