import { invoke } from "@tauri-apps/api/core"
import { useCallback, useEffect, useRef, useState } from "react"

export function usePlaybackReachability(online: boolean) {
  const [available, setAvailable] = useState<boolean | null>(null)
  const active = useRef(0)
  const pending = useRef<Promise<boolean> | null>(null)

  const refresh = useCallback(() => {
    if (!online || !navigator.onLine) return Promise.resolve(false)
    if (pending.current) return pending.current

    const check = active.current
    pending.current = invoke<boolean>("youtube_reachable")
      .catch(() => false)
      .then((reachable) => {
        if (check !== active.current) return false
        const result = reachable && navigator.onLine
        setAvailable(result)
        pending.current = null
        return result
      })
    return pending.current
  }, [online])

  useEffect(() => {
    setAvailable(null)
    if (!online) return

    const refreshWhenVisible = () => {
      if (document.visibilityState === "visible") void refresh()
    }
    void refresh()
    window.addEventListener("focus", refreshWhenVisible)
    document.addEventListener("visibilitychange", refreshWhenVisible)
    const timer = window.setInterval(refreshWhenVisible, 15_000)
    return () => {
      active.current++
      pending.current = null
      window.clearInterval(timer)
      window.removeEventListener("focus", refreshWhenVisible)
      document.removeEventListener("visibilitychange", refreshWhenVisible)
    }
  }, [online, refresh])

  return {
    available: online ? available : false,
    refresh,
  }
}
