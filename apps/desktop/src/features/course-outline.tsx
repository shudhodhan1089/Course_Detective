import { useEffect, useState } from "react"
import { invoke } from "@tauri-apps/api/core"
import { Check, Circle } from "lucide-react"
import { Button, CourseProgress, formatTime } from "../components/ui"
import type { CourseDetail, Lesson } from "../stores/library"
import { StudyActivity } from "./study-activity"
import { StudySchedule } from "./study-schedule"
import { CoursePlacement } from "./course-placement"

interface OutlineChapter {
  lessonId: string
  summary: string | null
  sectionHeadings: string[]
}

type OutlineEntry =
  | { kind: "topic"; title: string; chapters: OutlineChapter[] }
  | { kind: "gap"; startSeconds: number; endSeconds: number }

interface OutlineResult {
  entries: OutlineEntry[]
}

export function CourseOutline({ course, activeLessonId, revision, activityRevision, onSelect }: {
  course: CourseDetail
  activeLessonId: string
  revision: number
  activityRevision: number
  onSelect: (lessonId: string) => void
}) {
  const [result, setResult] = useState<{ courseId: string; entries: OutlineEntry[] | null }>()
  const [retry, setRetry] = useState(0)
  const { id, hasCaptions } = course

  useEffect(() => {
    if (!hasCaptions) return
    let active = true
    void invoke<OutlineResult>("get_course_outline", { courseId: id }).then(
      ({ entries }) => { if (active) setResult({ courseId: id, entries }) },
      () => { if (active) setResult({ courseId: id, entries: null }) },
    )
    return () => { active = false }
  }, [id, hasCaptions, revision, retry])

  const entries = hasCaptions && result?.courseId === id ? result.entries : undefined
  const lessonsById = new Map(course.lessons.map((lesson) => [lesson.id, lesson]))

  function chapter(lesson: Lesson, content?: OutlineChapter) {
    return (
      <li key={lesson.id}>
        <button type="button" className="chapter-link" aria-current={lesson.id === activeLessonId ? "step" : undefined} onClick={() => onSelect(lesson.id)}>
          {lesson.completed ? <Check size={16} aria-label="Complete" /> : <Circle size={16} aria-hidden />}
          <span><strong>{lesson.title}</strong><small>{formatTime(lesson.startSeconds)} to {formatTime(lesson.endSeconds)}</small></span>
        </button>
        {content?.summary && (
          <details className="outline-chapter-summary">
            <summary>Lesson summary</summary>
            <p>{content.summary}</p>
            {content.sectionHeadings.length > 0 && (
              <ul>{content.sectionHeadings.map((heading, index) => <li key={index}>{heading}</li>)}</ul>
            )}
          </details>
        )}
      </li>
    )
  }

  return (
    <section className="chapter-list panel" aria-label="Course outline">
      <h2>Course outline</h2>
      <CourseProgress course={course} />
      <StudyActivity key={id} courseId={id} revision={activityRevision} />
      <StudySchedule key={`schedule:${id}`} course={course} />
      {hasCaptions && <CoursePlacement key={`placement:${id}`} courseId={id} revision={revision} />}
      {entries === null && (
        <p className="outline-unavailable">Outline unavailable. <Button variant="ghost" onClick={() => setRetry((value) => value + 1)}>Retry outline</Button></p>
      )}
      <ol>
        {!entries?.length ? course.lessons.map((lesson) => chapter(lesson)) : entries.map((entry) => {
          if (entry.kind === "gap") return (
            <li className="outline-gap" key={`gap:${entry.startSeconds}`}>
              Uncovered interval <span>{formatTime(entry.startSeconds)} to {formatTime(entry.endSeconds)}</span>
            </li>
          )
          return (
            <li className="outline-topic" key={entry.chapters[0]?.lessonId}>
              <h3>{entry.title}</h3>
              <ol>{entry.chapters.map((content) => {
                const lesson = lessonsById.get(content.lessonId)
                return lesson ? chapter(lesson, content) : null
              })}</ol>
            </li>
          )
        })}
      </ol>
    </section>
  )
}
