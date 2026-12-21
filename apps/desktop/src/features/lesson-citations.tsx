import { useEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button, formatTime } from "../components/ui"
import "../theme/lesson-citations.css"

interface Citation {
  id: string
  startMs: number
  endMs: number
  text: string
  aiDerived?: boolean
}

function isAiDerived(reference: Citation) {
  return reference.aiDerived ?? reference.id.startsWith("video:")
}

export function useLessonCitations(courseId: string, lessonId: string, evidenceIds: string[]) {
  const [loaded, setLoaded] = useState<{ evidenceIds: string[]; citations: Map<string, Citation>; incomplete: boolean }>()

  useEffect(() => {
    if (!evidenceIds.length) return
    let active = true
    void invoke<Citation[]>("local_draft_citations", { courseId, lessonId, evidenceIds }).then(
      (result) => {
        if (!active) return
        const citations = new Map(result.map((item) => [item.id, item]))
        setLoaded({ evidenceIds, citations, incomplete: evidenceIds.some((id) => !citations.has(id)) })
      },
      () => { if (active) setLoaded({ evidenceIds, citations: new Map(), incomplete: true }) },
    )
    return () => { active = false }
  }, [courseId, lessonId, evidenceIds])

  return loaded?.evidenceIds === evidenceIds ? loaded : undefined
}

export function CaptionReferences({ evidenceIds, citations, canReplay, onReplay }: {
  evidenceIds: string[]
  citations?: Map<string, Citation>
  canReplay: boolean
  onReplay: (startSeconds: number, endSeconds: number) => void
}) {
  const captions = evidenceIds.flatMap((id) => {
    const caption = citations?.get(id)
    return caption ? [caption] : []
  })
  if (!captions.length) return null
  const label = captions.every(isAiDerived) ? "AI-derived video evidence"
    : captions.some(isAiDerived) ? "Source references" : "Referenced captions"

  return (
    <ul className="draft-evidence" aria-label={label}>
      {captions.map((reference) => {
        const { id, startMs, endMs, text } = reference
        const fromVideo = isAiDerived(reference)
        const start = formatTime(startMs / 1000)
        const end = formatTime(endMs / 1000)
        return (
          <li key={id}>
            <details>
              <summary>{fromVideo && "AI-derived video evidence · "}{start === end ? start : `${start}–${end}`}</summary>
              <blockquote>{text}</blockquote>
              <Button variant="secondary" disabled={!canReplay} onClick={() => onReplay(startMs / 1000, endMs / 1000)}>
                {fromVideo ? "Replay evidence" : "Replay caption"}
              </Button>
            </details>
          </li>
        )
      })}
    </ul>
  )
}
