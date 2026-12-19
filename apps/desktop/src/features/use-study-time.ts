import { useEffect } from "react"
import { invoke } from "@tauri-apps/api/core"
import { createStudyClock } from "./study-clock"

export function useStudyTime(courseId: string | undefined, onSaved: () => void) {
  useEffect(() => {
    if (!courseId) return
    const sessionId = crypto.randomUUID()
    const clock = createStudyClock(performance.now())
    let savedMs = 0
    let disposed = false
    const visible = () => document.visibilityState === "visible" && document.hasFocus()
    const interact = (event: Event) => {
      if (event.isTrusted && visible()) clock.interact(performance.now())
    }
    const flush = () => {
      const elapsedMs = Math.floor(clock.read(performance.now()))
      if (elapsedMs <= savedMs) return
      void invoke("record_study_time", { courseId, sessionId, elapsedMs }).then(() => {
        if (elapsedMs <= savedMs) return
        savedMs = elapsedMs
        if (!disposed) onSaved()
      }, () => undefined)
    }
    const pause = () => {
      clock.pause(performance.now())
      flush()
    }
    const visibility = () => { if (!visible()) pause() }
    const signals = ["pointerdown", "keydown", "wheel"]
    signals.forEach((name) => window.addEventListener(name, interact, { passive: true, capture: true }))
    window.addEventListener("blur", pause)
    document.addEventListener("visibilitychange", visibility)
    const timer = window.setInterval(() => {
      if (visible()) flush()
      else pause()
    }, 15_000)

    return () => {
      disposed = true
      window.clearInterval(timer)
      signals.forEach((name) => window.removeEventListener(name, interact, true))
      window.removeEventListener("blur", pause)
      document.removeEventListener("visibilitychange", visibility)
      pause()
    }
  }, [courseId, onSaved])
}
