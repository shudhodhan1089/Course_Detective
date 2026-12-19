import { useEffect, useRef, useState } from "react"
import type { FormEvent } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Button } from "../components/ui"
import { describeError } from "../stores/library"
import "../theme/flashcards.css"

interface Flashcard {
  id: string
  front: string
  back: string
  dueAtMs: number
  revision: number
}

type CardEditor = Pick<Flashcard, "front" | "back"> & { card?: Flashcard }

export function ChapterFlashcards({ courseId, lessonId, onChange }: { courseId: string; lessonId: string; onChange: () => void }) {
  const [opened, setOpened] = useState(false)
  const [cards, setCards] = useState<Flashcard[]>()
  const [clock, setClock] = useState(Date.now)
  const [editor, setEditor] = useState<CardEditor>()
  const [revealed, setRevealed] = useState<Flashcard>()
  const [deleteId, setDeleteId] = useState<string>()
  const [error, setError] = useState("")
  const [busy, setBusy] = useState(false)
  const [retry, setRetry] = useState(0)
  const operation = useRef(false)
  const scope = { courseId, lessonId }
  const ordered = [...(cards ?? [])].sort((left, right) => left.dueAtMs - right.dueAtMs)
  const due = ordered.filter((card) => card.dueAtMs <= clock)
  const future = ordered.find((card) => card.dueAtMs > clock)
  const next = due[0]
  const answerVisible = next && revealed?.id === next.id && revealed.revision === next.revision

  useEffect(() => {
    if (!opened) return
    let active = true
    void invoke<Flashcard[]>("list_lesson_flashcards", { courseId, lessonId }).then(
      (items) => {
        if (active) {
          setCards(items)
          setClock(Date.now())
        }
      },
      (issue) => { if (active) setError(describeError(issue, "Could not open this chapter's flashcards.")) },
    )
    return () => { active = false }
  }, [courseId, lessonId, opened, retry])

  const nextDueAt = future?.dueAtMs
  useEffect(() => {
    if (nextDueAt === undefined) return
    const delay = Math.min(2 ** 31 - 1, Math.max(0, nextDueAt - Date.now() + 50))
    const timer = window.setTimeout(() => setClock(Date.now()), delay)
    return () => window.clearTimeout(timer)
  }, [nextDueAt, clock])

  async function run<T>(request: () => Promise<T>, apply: (result: T) => void, fallback: string) {
    if (operation.current) return
    operation.current = true
    setBusy(true)
    setError("")
    try {
      apply(await request())
      setClock(Date.now())
    } catch (issue) {
      setError(describeError(issue, fallback))
    } finally {
      setBusy(false)
      operation.current = false
    }
  }

  function saveCard(card: Flashcard) {
    setCards((previous) => [...(previous ?? []).filter((item) => item.id !== card.id), card])
    setRevealed(undefined)
    onChange()
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!editor || !editor.front.trim() || !editor.back.trim()) return
    const values = { ...scope, front: editor.front, back: editor.back }
    const original = editor.card
    void run(
      () => original
        ? invoke<Flashcard>("update_flashcard", { ...values, cardId: original.id, expectedRevision: original.revision })
        : invoke<Flashcard>("create_flashcard", values),
      (card) => { saveCard(card); setEditor(undefined) },
      "Could not save this flashcard.",
    )
  }

  function review(rating: "again" | "remembered") {
    if (!next || !answerVisible) return
    void run(
      () => invoke<Flashcard>("review_flashcard", { ...scope, cardId: next.id, expectedRevision: next.revision, rating }),
      saveCard,
      "Could not save this review.",
    )
  }

  function remove(card: Flashcard) {
    void run(
      () => invoke("delete_flashcard", { ...scope, cardId: card.id }),
      () => {
        setCards((previous) => previous?.filter((item) => item.id !== card.id))
        if (editor?.card?.id === card.id) setEditor(undefined)
        setDeleteId(undefined)
        onChange()
      },
      "Could not delete this flashcard.",
    )
  }

  return (
    <details className="chapter-flashcards panel" onToggle={(event) => { if (event.currentTarget.open) setOpened(true) }}>
      <summary>Flashcards</summary>
      <div className="chapter-flashcards-body">
        {opened && !cards && !error && <p role="status">Loading flashcards…</p>}
        {error && (
          <div role="alert" className="error-message">
            {error} <Button variant="secondary" disabled={busy} onClick={() => { setError(""); setRetry((value) => value + 1) }}>Refresh flashcards</Button>
          </div>
        )}
        {cards && (
          <>
            {cards.length > 0 && <p role="status">{due.length} of {cards.length} due</p>}
            {next ? (
              <div className="flashcard-review">
                <p className="flashcard-front">{next.front}</p>
                {answerVisible ? (
                  <>
                    <p className="flashcard-answer">{next.back}</p>
                    <div className="flashcard-actions">
                      <Button variant="secondary" disabled={busy} onClick={() => review("again")}>Again</Button>
                      <Button disabled={busy} onClick={() => review("remembered")}>Remembered</Button>
                    </div>
                  </>
                ) : <Button variant="secondary" disabled={busy} onClick={() => setRevealed(next)}>Show answer</Button>}
              </div>
            ) : future ? (
              <p>Next review <time dateTime={new Date(future.dueAtMs).toISOString()}>{new Date(future.dueAtMs).toLocaleString()}</time></p>
            ) : <p>No flashcards in this chapter yet.</p>}

            {editor ? (
              <form className="flashcard-editor" onSubmit={submit}>
                <label>Question<textarea rows={2} required disabled={busy} value={editor.front}
                  onChange={(event) => setEditor({ ...editor, front: event.target.value })} /></label>
                <label>Answer<textarea rows={3} required disabled={busy} value={editor.back}
                  onChange={(event) => setEditor({ ...editor, back: event.target.value })} /></label>
                <div className="flashcard-actions">
                  <Button type="submit" disabled={busy || !editor.front.trim() || !editor.back.trim()}>Save flashcard</Button>
                  <Button variant="ghost" disabled={busy} onClick={() => setEditor(undefined)}>Cancel edit</Button>
                </div>
              </form>
            ) : <Button variant="secondary" disabled={busy} onClick={() => setEditor({ front: "", back: "" })}>Add flashcard</Button>}

            {cards.length > 0 && (
              <details className="flashcard-management">
                <summary>Manage flashcards</summary>
                <ul>
                  {ordered.map((card) => (
                    <li key={card.id}>
                      <span>{card.front}</span>
                      <div className="flashcard-actions">
                        {deleteId === card.id ? (
                          <>
                            <span>Delete this flashcard?</span>
                            <Button variant="danger" disabled={busy} onClick={() => remove(card)}>Delete flashcard</Button>
                            <Button variant="ghost" disabled={busy} onClick={() => setDeleteId(undefined)}>Keep flashcard</Button>
                          </>
                        ) : (
                          <>
                            <Button variant="ghost" disabled={busy || editor !== undefined}
                              onClick={() => setEditor({ front: card.front, back: card.back, card })}>Edit</Button>
                            <Button variant="ghost" disabled={busy} onClick={() => setDeleteId(card.id)}>Delete</Button>
                          </>
                        )}
                      </div>
                    </li>
                  ))}
                </ul>
              </details>
            )}
          </>
        )}
      </div>
    </details>
  )
}
