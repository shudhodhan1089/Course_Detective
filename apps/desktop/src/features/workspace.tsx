import { useEffect, useRef, useState } from "react"
import {
  Archive, ArchiveRestore, ArrowLeft, ArrowUpRight, Check, Circle, Clock3,
  Pin, PinOff, Play, Trash2,
} from "lucide-react"
import { Button, CourseProgress, formatTime } from "../components/ui"
import { openYouTube, playLesson } from "../player/playback"
import { usePlaybackReachability } from "../player/reachability"
import { cuePageSize, describeError, listLessonCues, useLibrary } from "../stores/library"
import type { CourseDetail, Cue, Lesson } from "../stores/library"
import { CloudGeneration } from "./cloud-generation"

export function Workspace({ id, online, onBack, onDeleted }: {
  id: string
  online: boolean
  onBack: () => void
  onDeleted: () => void
}) {
  const { open, update, complete, remove } = useLibrary()
  const [course, setCourse] = useState<CourseDetail>()
  const [lessonId, setLessonId] = useState("")
  const [loading, setLoading] = useState(true)
  const [retry, setRetry] = useState(0)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  const operation = useRef(false)
  const confirm = useRef<HTMLDialogElement>(null)
  const playback = usePlaybackReachability(online)

  useEffect(() => {
    let active = true
    void open(id).then((result) => {
      if (!active) return
      setCourse(result)
      setLessonId((result.lessons.find((lesson) => !lesson.completed) ?? result.lessons[0])?.id ?? "")
    }, (issue) => {
      if (active) setError(describeError(issue, "Could not open the course."))
    }).finally(() => {
      if (active) setLoading(false)
    })
    return () => { active = false }
  }, [id, open, retry])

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

  const lesson = course?.lessons.find((item) => item.id === lessonId)
  return (
    <>
      <Button variant="ghost" className="back-button" onClick={onBack}><ArrowLeft size={17} aria-hidden /> Back to library</Button>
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
              <Button variant="danger" disabled={busy} onClick={() => confirm.current?.showModal()}><Trash2 size={16} aria-hidden /> Delete</Button>
            </div>
          </div>
          <div className="workspace-grid">
            <section className="chapter-list panel" aria-label="Course chapters">
              <h2>Chapters</h2>
              <CourseProgress course={course} />
              <ol>
                {course.lessons.map((item) => (
                  <li key={item.id}>
                    <button type="button" className="chapter-link" aria-current={item.id === lesson?.id ? "step" : undefined} onClick={() => { setLessonId(item.id); setError("") }}>
                      {item.completed ? <Check size={16} aria-label="Complete" /> : <Circle size={16} aria-hidden />}
                      <span><strong>{item.title}</strong><small>{formatTime(item.startSeconds)} to {formatTime(item.endSeconds)}</small></span>
                    </button>
                  </li>
                ))}
              </ol>
            </section>
            {lesson && (
              <section className="lesson-section">
                <div className="lesson-header panel">
                  <div><h2>{lesson.title}</h2><p><Clock3 size={15} aria-hidden />{formatTime(lesson.startSeconds)} to {formatTime(lesson.endSeconds)}</p></div>
                  <div className="lesson-actions">
                    <Button disabled={playback.available !== true || busy} onClick={() => void runPlayback(async () => { await playLesson(course.videoId, lesson) }, "Could not open the player. Try YouTube in your browser.")}><Play size={17} aria-hidden /> Play lesson</Button>
                    <Button variant="secondary" disabled={playback.available !== true || busy} onClick={() => void runPlayback(() => openYouTube(course.videoId, lesson.startSeconds), "Could not open YouTube.")}>Open YouTube <ArrowUpRight size={17} aria-hidden /></Button>
                    <Button variant={lesson.completed ? "ghost" : "secondary"} disabled={busy} onClick={() => void run(async () => setCourse(await complete(id, lesson.id, !lesson.completed)), "Could not update lesson progress.")}>
                      <Check size={17} aria-hidden />{lesson.completed ? "Mark incomplete" : "Mark complete"}
                    </Button>
                  </div>
                  {playback.available === null && <p role="status">Checking playback connection…</p>}
                  {playback.available === false && <p role="status">Video playback requires a connection to YouTube. Your captions and progress are available here.</p>}
                </div>
                <Captions key={lesson.id} course={course} lesson={lesson} online={playback.available === true && !busy} onOpen={(start) => void runPlayback(() => openYouTube(course.videoId, start), "Could not open YouTube.")} />
                <CloudGeneration courseId={course.id} lessonId={lesson.id} hasCaptions={course.hasCaptions} online={online}
                  canReplay={playback.available === true && !busy}
                  onReplay={(startSeconds, endSeconds) => void runPlayback(async () => {
                    await playLesson(course.videoId, { startSeconds, endSeconds })
                  }, "Could not replay this caption.")}
                />
              </section>
            )}
          </div>
          <dialog ref={confirm} className="confirm-dialog panel" aria-labelledby="confirm-title">
            <h2 id="confirm-title">Delete this course?</h2>
            <p>This removes <strong>{course.title}</strong>, its imported captions and lesson progress from this device.</p>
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

function Captions({ course, lesson, online, onOpen }: {
  course: CourseDetail
  lesson: Lesson
  online: boolean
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
      {!hasCaptions && <p>No caption file was imported for this course.</p>}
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
