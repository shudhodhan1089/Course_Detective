import type { ButtonHTMLAttributes, ReactNode } from "react"
import { ArrowUpRight, BookOpen, ChevronRight, Pin, Route } from "lucide-react"
import type { CourseSummary } from "../stores/library"

export function Button({ variant = "primary", className = "", ...props }: ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "primary" | "secondary" | "ghost" | "danger"
}) {
  return <button className={`button button--${variant} ${className}`} type="button" {...props} />
}

export function EmptyState({ title, children, action }: { title: string; children: ReactNode; action?: ReactNode }) {
  return (
    <div className="empty-state panel">
      <div className="empty-icon"><BookOpen size={23} aria-hidden /></div>
      <div><h3>{title}</h3><p>{children}</p></div>
      {action}
    </div>
  )
}

export function CourseCard({ course, onOpen }: { course: CourseSummary; onOpen: () => void }) {
  return (
    <button className="course-card panel" type="button" onClick={onOpen}>
      <span className="course-icon"><Route size={22} aria-hidden /></span>
      <span className="course-card-body">
        <strong>{course.title}</strong>
        <span>{course.creator}</span>
        <CourseProgress course={course} />
      </span>
      {course.pinned && <Pin size={15} aria-label="Pinned" className="course-pin" />}
      <ArrowUpRight size={17} className="course-arrow" aria-hidden />
    </button>
  )
}

export function CourseProgress({ course }: { course: Pick<CourseSummary, "completedLessons" | "lessonCount"> }) {
  const { completedLessons, lessonCount } = course
  return (
    <span className="course-progress">
      <progress aria-label="Lesson progress" max={Math.max(1, lessonCount)} value={completedLessons} />
      <span>{completedLessons} of {lessonCount} complete</span>
    </span>
  )
}

export function SectionHead({ title, action, onAction }: { title: string; action?: string; onAction?: () => void }) {
  return (
    <div className="section-head">
      <h2>{title}</h2>
      {action && <Button variant="ghost" onClick={onAction}>{action}<ChevronRight size={15} aria-hidden /></Button>}
    </div>
  )
}

export function formatTime(seconds: number) {
  const whole = Math.floor(seconds)
  const minutes = Math.floor(whole / 60) % 60
  const secs = String(whole % 60).padStart(2, "0")
  const hours = Math.floor(whole / 3600)
  return hours ? `${hours}:${String(minutes).padStart(2, "0")}:${secs}` : `${minutes}:${secs}`
}

export function parseTime(value: string) {
  const trimmed = value.trim()
  if (!/^\d+(?::[0-5]\d){0,2}(?:\.\d{1,3})?$/.test(trimmed)) return NaN
  return trimmed.split(":").reduce((total, part) => total * 60 + Number(part), 0)
}
