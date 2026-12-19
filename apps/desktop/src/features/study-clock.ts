const idleAfterMs = 60_000

export function createStudyClock(startedAt: number) {
  let checkedAt = startedAt
  let activeUntil = startedAt
  let elapsed = 0

  function read(now: number) {
    if (now < checkedAt) return elapsed
    elapsed += Math.max(0, Math.min(now, activeUntil) - checkedAt)
    checkedAt = now
    return elapsed
  }

  return {
    interact(now: number) {
      read(now)
      activeUntil = now + idleAfterMs
    },
    pause(now: number) {
      read(now)
      activeUntil = now
    },
    read,
  }
}
