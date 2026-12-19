import { invoke } from "@tauri-apps/api/core"
import { create } from "zustand"

export interface CourseSummary {
  id: string
  title: string
  creator: string
  videoId: string
  courseMinutes: number
  lessonCount: number
  completedLessons: number
  archived: boolean
  pinned: boolean
  updatedAt: string
}

export interface Chapter {
  title: string
  startSeconds: number
  endSeconds: number
}

export interface Lesson extends Chapter {
  id: string
  completed: boolean
}

export interface CourseDetail extends CourseSummary {
  youtubeUrl: string
  hasCaptions: boolean
  lessons: Lesson[]
}

interface NewCourse {
  title: string
  creator: string
  youtubeUrl: string
  chapters: Chapter[]
  planFromCaptions?: boolean
  captionPath?: string
}

export interface Cue {
  startSeconds: number
  endSeconds: number
  text: string
}

interface Library {
  courses: CourseSummary[]
  status: "loading" | "ready" | "error"
  load: () => Promise<void>
  add: (input: NewCourse) => Promise<CourseDetail>
  attachCaptions: (courseId: string, captionPath: string) => Promise<CourseDetail>
  importSyncLayout: () => Promise<CourseDetail | null>
  open: (id: string) => Promise<CourseDetail>
  update: (id: string, change: Partial<Pick<CourseSummary, "pinned" | "archived">>) => Promise<CourseDetail>
  complete: (courseId: string, lessonId: string, completed: boolean) => Promise<CourseDetail>
  remove: (id: string) => Promise<void>
}

export function describeError(error: unknown, fallback: string): string {
  if (typeof error === "string" && error.trim()) return error
  if (error instanceof Error && error.message) return error.message
  if (error && typeof error === "object" && "message" in error && typeof error.message === "string") {
    return error.message
  }
  return fallback
}

export const useLibrary = create<Library>((set, get) => {
  function keep(course: CourseDetail) {
    const { youtubeUrl, hasCaptions, lessons, ...summary } = course
    set(({ courses }) => ({ courses: [summary, ...courses.filter(({ id }) => id !== course.id)] }))
    return course
  }

  let requests = 0
  return {
    courses: [],
    status: "loading",
    async load() {
      const request = ++requests
      set({ status: "loading" })
      try {
        const courses = await invoke<CourseSummary[]>("list_courses")
        if (request === requests) set({ status: "ready", courses })
      } catch {
        if (request === requests) set({ status: "error" })
      }
    },
    async add(input) {
      const course = await invoke<CourseDetail>("create_course", { input })
      keep(course)
      if (get().status !== "ready") await get().load()
      return course
    },
    async attachCaptions(courseId, captionPath) {
      return keep(await invoke<CourseDetail>("attach_course_captions", { courseId, captionPath }))
    },
    async importSyncLayout() {
      const course = await invoke<CourseDetail | null>("import_sync_layout")
      return course ? keep(course) : null
    },
    open: (id) => invoke("get_course", { id }),
    async update(id, change) {
      return keep(await invoke<CourseDetail>("update_course", { id, ...change }))
    },
    async complete(courseId, lessonId, completed) {
      return keep(await invoke<CourseDetail>("set_lesson_completed", { courseId, lessonId, completed }))
    },
    async remove(id) {
      await invoke("delete_course", { id })
      set(({ courses }) => ({ courses: courses.filter((course) => course.id !== id) }))
    },
  }
})

export const cuePageSize = 50

export function listLessonCues(courseId: string, lessonId: string, offset: number) {
  return invoke<Cue[]>("list_lesson_cues", { courseId, lessonId, offset, limit: cuePageSize + 1 })
}
