import { useCallback, useEffect, useRef, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import {
  Archive, ArchiveRestore, ArrowLeft, ArrowUpRight, Check, Clock3,
  Pin, PinOff, Play, Trash2,
} from "lucide-react"
import { Button, formatTime } from "../components/ui"
import { openYouTube, playLesson } from "../player/playback"
import { usePlaybackReachability } from "../player/reachability"
import { cuePageSize, describeError, listLessonCues, useLibrary } from "../stores/library"
import type { CourseDetail, Cue, Lesson } from "../stores/library"
import { CloudGeneration } from "./cloud-generation"
import { CourseOutline } from "./course-outline"
import { LessonNotes, flushLessonNoteWrites } from "./lesson-notes"
import { ChapterFlashcards } from "./chapter-flashcards"
import { LessonQuiz } from "./lesson-quiz"
import { chooseCaptionFile } from "./caption-file"
import { useStudyTime } from "./use-study-time"

export function Workspace({ id, online, backLabel, onBack, onDeleted, initialLessonId, onOpenDraft }: {
  id: string
  online: boolean
  backLabel: string
  onBack: () => void
  onDeleted: () => void
  initialLessonId?: string
  onOpenDraft: (courseId: string, lessonId: string) => void
}) {
  const { open, update, complete, remove, attachCaptions, load } = useLibrary()
  const [course, setCourse] = useState<CourseDetail>()
  const [lessonId, setLessonId] = useState("")
  const [loading, setLoading] = useState(true)
  const [retry, setRetry] = useState(0)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  const [outlineRevision, setOutlineRevision] = useState(0)
  const [activityRevision, setActivityRevision] = useState(0)
  const [syncRevision, setSyncRevision] = useState(0)
  const [syncing, setSyncing] = useState(false)
  const [exported, setExported] = useState("")
  const operation = useRef(false)
  const confirm = useRef<HTMLDialogElement>(null)
  const playback = usePlaybackReachability(online)
  const refreshOutline = useCallback(() => setOutlineRevision((revision) => revision + 1), [])
  const refreshActivity = useCallback(() => setActivityRevision((revision) => revision + 1), [])
  const refreshAfterSync = useCallback(async () => {
    setSyncRevision((revision) => revision + 1)
    refreshActivity()
    try {
      const detail = await open(id)
      setCourse(detail)
    } catch (issue) {
      setError(describeError(issue, "Could not reload the synced course."))
    }
    await load()
  }, [id, open, load, refreshActivity])
  useStudyTime(course?.id, refreshActivity)

  useEffect(() => {
    let active = true
    void open(id).then((result) => {
      if (!active) return
      setCourse(result)
      setLessonId((result.lessons.find((lesson) => lesson.id === initialLessonId) ??
        result.lessons.find((lesson) => !lesson.completed) ?? result.lessons[0])?.id ?? "")
    }, (issue) => {
      if (active) setError(describeError(issue, "Could not open the course."))
    }).finally(() => {
      if (active) setLoading(false)
    })
    return () => { active = false }
  }, [id, open, retry, initialLessonId])

  async function run(action: () => Promise<void>, fallback: string) {
    if (operation.current) return
    operation.current = true
    setBusy(true)
    setError("")
    try {
      await action()
    } catch (issue) {
      setError(describeError(issue, fallback))
    } finally {
      operation.current = false
      setBusy(false)
    }
  }

  function runPlayback(action: () => Promise<void>, fallback: string) {
    return run(async () => {
      if (!await playback.refresh()) throw new Error("YouTube is unreachable. Your captions and progress are still available.")
      await action()
    }, fallback)
  }

  function replayCaption(startSeconds: number, endSeconds: number) {
    if (!course) return
    void runPlayback(async () => {
      await playLesson(course.videoId, { startSeconds, endSeconds })
    }, "Could not replay this video segment.")
  }

  function exportCourse(format: "markdown" | "json" | "sync") {
    setExported("")
    void run(async () => {
      const file = format === "sync"
        ? await invoke<string | null>("export_sync_layout", { courseId: id })
        : await invoke<string | null>("export_course", { courseId: id, format })
      if (file) setExported(file)
    }, "Could not export this course.")
  }

  function importCaptions() {
    void run(async () => {
      const path = await chooseCaptionFile()
      if (path) setCourse(await attachCaptions(id, path))
    }, "Could not import captions.")
  }

  const lesson = course?.lessons.find((item) => item.id === lessonId)
  return (
    <>
      <Button variant="ghost" className="back-button" onClick={onBack}><ArrowLeft size={17} aria-hidden /> {backLabel}</Button>
      {error && <p className="error-message" role="alert">{error}</p>}
      {loading && <p className="status-line" role="status">Opening course…</p>}
      {!loading && !course && <Button variant="secondary" onClick={() => { setError(""); setLoading(true); setRetry((value) => value + 1) }}>Try again</Button>}
      {course && (
        <>
          <div className="page-heading workspace-heading">
            <div><h1>{course.title}</h1><p>By {course.creator} {course.archived && <span className="state-pill">Archived</span>}</p></div>
            <div className="course-actions">
              <Button variant="secondary" disabled={busy} aria-pressed={course.pinned} onClick={() => void run(async () => setCourse(await update(id, { pinned: !course.pinned })), "Could not change pin.")}>
                {course.pinned ? <PinOff size={16} aria-hidden /> : <Pin size={16} aria-hidden />}{course.pinned ? "Unpin" : "Pin"}
              </Button>
              <Button variant="secondary" disabled={busy} onClick={() => void run(async () => setCourse(await update(id, { archived: !course.archived })), "Could not change archive status.")}>
                {course.archived ? <ArchiveRestore size={16} aria-hidden /> : <Archive size={16} aria-hidden />}{course.archived ? "Restore" : "Archive"}
              </Button>
              <details className="course-export">
                <summary>Export course</summary>
                <div>
                  <Button variant="secondary" disabled={busy} onClick={() => exportCourse("markdown")}>Markdown</Button>
                  <Button variant="secondary" disabled={busy} onClick={() => exportCourse("json")}>JSON</Button>
                  <Button variant="secondary" disabled={busy} onClick={() => exportCourse("sync")}>Sync layout</Button>
                </div>
              </details>
              <Button variant="danger" disabled={busy || syncing} onClick={() => confirm.current?.showModal()}><Trash2 size={16} aria-hidden /> Delete</Button>
            </div>
          </div>
          {exported && <p className="status-line" role="status">Saved {exported}</p>}
          <div className="workspace-grid">
            <CourseOutline course={course} activeLessonId={lessonId} revision={outlineRevision} activityRevision={activityRevision}
              onSelect={(id) => { setLessonId(id); setError("") }} />
            {lesson && (
              <section className="lesson-section">
                <div className="lesson-header panel">
                  <div><h2>{lesson.title}</h2><p><Clock3 size={15} aria-hidden />{formatTime(lesson.startSeconds)} to {formatTime(lesson.endSeconds)}</p></div>
                  <div className="lesson-actions">
                    <Button disabled={playback.available !== true || busy} onClick={() => void runPlayback(async () => { await playLesson(course.videoId, lesson) }, "Could not open the player. Try YouTube in your browser.")}><Play size={17} aria-hidden /> Play lesson</Button>
                    <Button variant="secondary" disabled={playback.available !== true || busy} onClick={() => void runPlayback(() => openYouTube(course.videoId, lesson.startSeconds), "Could not open YouTube.")}>Open YouTube <ArrowUpRight size={17} aria-hidden /></Button>
                    <Button variant={lesson.completed ? "ghost" : "secondary"} disabled={busy || syncing} onClick={() => void run(async () => setCourse(await complete(id, lesson.id, !lesson.completed)), "Could not update lesson progress.")}>
                      <Check size={17} aria-hidden />{lesson.completed ? "Mark incomplete" : "Mark complete"}
                    </Button>
                  </div>
                  {playback.available === null && <p role="status">Checking playback connection…</p>}
                  {playback.available === false && <p role="status">Video playback requires a connection to YouTube. Your captions and progress are available here.</p>}
                </div>
                <Captions key={`captions:${lesson.id}`} course={course} lesson={lesson} online={playback.available === true && !busy}
                  importing={busy} onImport={importCaptions} onOpen={(start) => void runPlayback(() => openYouTube(course.videoId, start), "Could not open YouTube.")} />
                <CloudGeneration courseId={course.id} lessonId={lesson.id} chapterCount={course.lessons.length} hasCaptions={course.hasCaptions} online={online}
                  startSeconds={lesson.startSeconds} endSeconds={lesson.endSeconds}
                  canReplay={playback.available === true && !busy}
                  onDraftSaved={refreshOutline}
                  onSynced={refreshAfterSync}
                  onOpenDraft={(courseId, chapterId) => {
                    if (courseId === id && chapterId !== lessonId) setLessonId(chapterId)
                    else onOpenDraft(courseId, chapterId)
                  }}
                  onSyncBusy={setSyncing}
                  beforeSync={flushLessonNoteWrites}
                  onReplay={replayCaption}
                />
                <LessonQuiz key={`quiz:${lesson.id}`} courseId={course.id} lessonId={lesson.id}
                  revision={outlineRevision} canReplay={playback.available === true && !busy} onReplay={replayCaption}
                  onGradeSaved={refreshActivity} />
                <LessonNotes key={`notes:${lesson.id}`} courseId={course.id} lesson={lesson} editingDisabled={syncing} syncRevision={syncRevision}
                  canReplay={playback.available === true && !busy}
                  onReplay={(startSeconds) => void runPlayback(async () => {
                    await playLesson(course.videoId, { startSeconds, endSeconds: lesson.endSeconds })
                  }, "Could not replay this bookmark.")}
                />
                <ChapterFlashcards key={`flashcards:${lesson.id}`} courseId={course.id} lessonId={lesson.id}
                  onChange={refreshActivity} />
              </section>
            )}
          </div>
          <dialog ref={confirm} className="confirm-dialog panel" aria-labelledby="confirm-title">
            <h2 id="confirm-title">Delete this course?</h2>
            <p>This removes <strong>{course.title}</strong> and its local captions, notes, flashcards, saved drafts, quiz attempts and progress.</p>
            <div className="dialog-actions">
              <Button autoFocus variant="secondary" onClick={() => confirm.current?.close()}>Cancel</Button>
              <Button variant="danger" onClick={() => {
                confirm.current?.close()
                void run(async () => { await remove(id); onDeleted() }, "Could not delete the course.")
              }}>Delete course</Button>
            </div>
          </dialog>
        </>
      )}
    </>
  )
}

function Captions({ course, lesson, online, importing, onImport, onOpen }: {
  course: CourseDetail
  lesson: Lesson
  online: boolean
  importing: boolean
  onImport: () => void
  onOpen: (startSeconds: number) => void
}) {
  const [page, setPage] = useState(0)
  const [retry, setRetry] = useState(0)
  const [result, setResult] = useState<{ items: Cue[]; page: number; retry: number }>()
  const [failure, setFailure] = useState<{ page: number; retry: number; message: string }>()
  const { id, hasCaptions } = course
  useEffect(() => {
    if (!hasCaptions) return
    let active = true
    void listLessonCues(id, lesson.id, page * cuePageSize).then((items) => {
      if (active) setResult({ items, page, retry })
    }, (issue) => {
      if (active) setFailure({ page, retry, message: describeError(issue, "Could not read these captions.") })
    })
    return () => { active = false }
  }, [id, lesson.id, hasCaptions, page, retry])
  const current = result?.page === page && result.retry === retry ? result.items : undefined
  const cues = current?.slice(0, cuePageSize)
  const hasNext = (current?.length ?? 0) > cuePageSize
  const error = failure?.page === page && failure.retry === retry ? failure.message : undefined

  return (
    <section className="captions panel" aria-labelledby="captions-title">
      <h2 id="captions-title">Transcript</h2>
      {!hasCaptions && (
        <>
          <p>Import an SRT or WebVTT file you have permission to use for this video.</p>
          <Button variant="secondary" disabled={importing} onClick={onImport}>Import captions</Button>
        </>
      )}
      {hasCaptions && error && <div className="status-line" role="alert">{error} <Button variant="secondary" onClick={() => setRetry((value) => value + 1)}>Try again</Button></div>}
      {hasCaptions && !cues && !error && <p role="status">Loading captions…</p>}
      {cues && (cues.length > 0 ? (
        <ol className="cue-list" start={page * cuePageSize + 1}>
          {cues.map((cue, index) => (
            <li key={index}>
              <Button variant="ghost" className="cue-time" aria-label={`Open YouTube at ${formatTime(cue.startSeconds)}`} disabled={!online} onClick={() => onOpen(cue.startSeconds)}>{formatTime(cue.startSeconds)}</Button>
              <p>{cue.text}</p>
            </li>
          ))}
        </ol>
      ) : <p>{page === 0 ? "The imported captions contain no cues in this chapter." : "No more captions."}</p>)}
      {(page > 0 || hasNext) && (
        <div className="pagination">
          <Button variant="secondary" disabled={page === 0} onClick={() => setPage(page - 1)}>Previous captions</Button>
          <Button variant="secondary" disabled={!hasNext} onClick={() => setPage(page + 1)}>Next captions</Button>
        </div>
      )}
    </section>
  )
}
