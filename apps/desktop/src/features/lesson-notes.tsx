import { useEffect, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Play, Plus } from "lucide-react"
import { Button, formatTime, parseTime } from "../components/ui"
import { describeError } from "../stores/library"
import type { Lesson } from "../stores/library"
import "../theme/lesson-notes.css"

interface NoteScope {
  courseId: string
  lessonId: string
}

interface LessonNote {
  id: string
  markdown: string
  timestampSeconds: number | null
}

interface NoteWrite {
  lessonId: string
  next: LessonNote | undefined
  done: Promise<void>
}

const pendingWrites = new Map<string, NoteWrite>()
const noteEncoder = new TextEncoder()
const maxNoteBytes = 32 * 1024

export async function flushLessonNoteWrites() {
  await Promise.all([...pendingWrites.values()].map(({ done }) => done))
}

function saveNote(scope: NoteScope, note: LessonNote) {
  const active = pendingWrites.get(note.id)
  if (active) {
    active.next = note
    return active.done
  }

  const queue: NoteWrite = {
    lessonId: scope.lessonId,
    next: note,
    done: Promise.resolve().then(async () => {
      try {
        while (queue.next) {
          const snapshot = queue.next
          queue.next = undefined
          try {
            await invoke("save_lesson_note", {
              ...scope, noteId: snapshot.id, markdown: snapshot.markdown, timestampSeconds: snapshot.timestampSeconds,
            })
          } catch (issue) {
            if (!queue.next) throw issue
          }
        }
      } finally {
        pendingWrites.delete(note.id)
      }
    }),
  }
  pendingWrites.set(note.id, queue)
  return queue.done
}

export function LessonNotes({ courseId, lesson, canReplay, onReplay, editingDisabled, syncRevision }: {
  courseId: string
  lesson: Lesson
  canReplay: boolean
  editingDisabled?: boolean
  syncRevision?: number
  onReplay: (startSeconds: number) => void
}) {
  const [opened, setOpened] = useState(false)
  const [notes, setNotes] = useState<LessonNote[]>()
  const [loadedRevision, setLoadedRevision] = useState(syncRevision)
  const [error, setError] = useState("")
  const [retry, setRetry] = useState(0)
  const [adding, setAdding] = useState(false)
  const scope = { courseId, lessonId: lesson.id }
  const newNote = useRef<string | null>(null)

  useEffect(() => {
    if (!opened) return
    let active = true
    const writes = [...pendingWrites.values()].filter((entry) => entry.lessonId === lesson.id)
    void Promise.allSettled(writes.map((entry) => entry.done)).then(() =>
      invoke<LessonNote[]>("list_lesson_notes", { courseId, lessonId: lesson.id }),
    ).then((items) => {
      if (active) {
        setNotes(items)
        setLoadedRevision(syncRevision)
      }
    }, (issue) => {
      if (active) setError(describeError(issue, "Could not read notes for this chapter."))
    })
    return () => { active = false }
  }, [courseId, lesson.id, opened, retry, syncRevision])

  async function addNote() {
    setAdding(true)
    setError("")
    try {
      const note = await invoke<LessonNote>("create_lesson_note", { ...scope })
      newNote.current = note.id
      setNotes((items) => [note, ...(items ?? [])])
    } catch (issue) {
      setError(describeError(issue, "Could not create a note."))
    } finally {
      setAdding(false)
    }
  }

  return (
    <details className="lesson-notes panel" onToggle={(event) => { if (event.currentTarget.open) setOpened(true) }}>
      <summary>Lesson notes</summary>
      <div className="lesson-notes-body">
        <Button variant="secondary" disabled={!notes || adding || editingDisabled} onClick={() => void addNote()}>
          <Plus size={15} aria-hidden /> Add note
        </Button>
        {error && <p className="error-message" role="alert">{error}</p>}
        {opened && !notes && (error
          ? <Button variant="secondary" onClick={() => { setError(""); setRetry((value) => value + 1) }}>Retry notes</Button>
          : <p role="status">Loading notes…</p>)}
        {notes?.length === 0 && <p>No notes for this chapter yet.</p>}
        {notes?.map((note) => (
          <NoteEditor key={`${note.id}:${loadedRevision}`} initial={note} scope={scope} focus={newNote.current === note.id}
            lesson={lesson} canReplay={canReplay} onReplay={onReplay} editingDisabled={editingDisabled}
            onDelete={() => setNotes((items) => items?.filter((item) => item.id !== note.id))} />
        ))}
      </div>
    </details>
  )
}

function bookmarkLabel(seconds: number | null) {
  if (seconds === null) return ""
  const ms = Math.round(seconds * 1000) % 1000
  return formatTime(seconds) + (ms ? "." + String(ms).padStart(3, "0").replace(/0+$/, "") : "")
}

function NoteEditor({ initial, scope, focus, lesson, canReplay, onReplay, onDelete, editingDisabled }: {
  initial: LessonNote
  scope: NoteScope
  focus: boolean
  lesson: Lesson
  canReplay: boolean
  editingDisabled?: boolean
  onReplay: (startSeconds: number) => void
  onDelete: () => void
}) {
  const [note, setNote] = useState(initial)
  const [time, setTime] = useState(() => bookmarkLabel(initial.timestampSeconds))
  const [timeError, setTimeError] = useState("")
  const [saveError, setSaveError] = useState("")
  const [saving, setSaving] = useState(false)
  const [confirming, setConfirming] = useState(false)
  const [deleting, setDeleting] = useState(false)
  const [deleteError, setDeleteError] = useState("")
  const current = useRef(initial)
  const version = useRef(0)
  const textInput = useRef<HTMLTextAreaElement>(null)

  useEffect(() => {
    if (focus) textInput.current?.focus()
  }, [focus])
  useEffect(() => () => { version.current++ }, [])

  function apply(update: Partial<LessonNote>) {
    const snapshot = { ...current.current, ...update }
    current.current = snapshot
    const revision = ++version.current
    setNote(snapshot)
    if (noteEncoder.encode(snapshot.markdown).length > maxNoteBytes) {
      setSaving(false)
      setSaveError("This note exceeds 32 KiB. Shorten it or split it into two notes.")
      return
    }
    setSaving(true)
    setSaveError("")
    void saveNote(scope, snapshot).then(
      () => { if (version.current === revision) setSaving(false) },
      (issue) => {
        if (version.current !== revision) return
        setSaveError(describeError(issue, "Could not save this note."))
        setSaving(false)
      },
    )
  }

  function saveBookmark() {
    const seconds = time.trim() ? Math.round(parseTime(time) * 1000) / 1000 : null
    if (seconds !== null && (!Number.isFinite(seconds) || seconds < lesson.startSeconds || seconds >= lesson.endSeconds)) {
      setTimeError(`Enter a timestamp at or after ${bookmarkLabel(lesson.startSeconds)} and before ${bookmarkLabel(lesson.endSeconds)}.`)
      return
    }
    setTimeError("")
    setTime(bookmarkLabel(seconds))
    if (seconds !== current.current.timestampSeconds) apply({ timestampSeconds: seconds })
  }

  async function remove() {
    setDeleting(true)
    setDeleteError("")
    try {
      await invoke("delete_lesson_note", { ...scope, noteId: note.id })
      onDelete()
    } catch (issue) {
      setDeleteError(describeError(issue, "Could not delete this note."))
      setDeleting(false)
    }
  }

  return (
    <article className="lesson-note">
      <label>Note Markdown
        <textarea ref={textInput} rows={4} value={note.markdown} disabled={deleting || editingDisabled}
          onChange={(event) => apply({ markdown: event.target.value })} />
      </label>
      <div className="lesson-note-bookmark">
        <label>Bookmark time
          <input value={time} placeholder="M:SS" disabled={deleting || editingDisabled} aria-invalid={Boolean(timeError)}
            onChange={(event) => { setTime(event.target.value); setTimeError("") }}
            onBlur={saveBookmark}
            onKeyDown={(event) => { if (event.key === "Enter") event.currentTarget.blur() }} />
        </label>
        {note.timestampSeconds !== null && (
          <Button variant="secondary" disabled={!canReplay || saving || Boolean(saveError || timeError)}
            onClick={() => { if (note.timestampSeconds !== null) onReplay(note.timestampSeconds) }}>
            <Play size={14} aria-hidden /> Replay bookmark
          </Button>
        )}
      </div>
      {timeError && <p className="error-message" role="alert">{timeError}</p>}
      {saveError && <p className="error-message" role="alert">{saveError} <Button variant="secondary" disabled={editingDisabled} onClick={() => apply({})}>Retry save</Button></p>}
      {deleteError && <p className="error-message" role="alert">{deleteError}</p>}
      <div className="lesson-note-actions">
        <span role="status">{saving ? "Saving…" : saveError ? "Unsaved changes" : "Saved on this device"}</span>
        {confirming ? (
          <>
            <span>Delete this note?</span>
            <Button variant="danger" disabled={deleting || saving || editingDisabled} onClick={() => void remove()}>Delete note</Button>
            <Button variant="ghost" disabled={deleting} onClick={() => setConfirming(false)}>Cancel</Button>
          </>
        ) : <Button variant="ghost" disabled={editingDisabled} onClick={() => setConfirming(true)}>Delete</Button>}
      </div>
    </article>
  )
}
