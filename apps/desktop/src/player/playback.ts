import { invoke } from "@tauri-apps/api/core"
import { openUrl } from "@tauri-apps/plugin-opener"
import type { Chapter } from "../stores/library"

export function playLesson(videoId: string, lesson: Pick<Chapter, "startSeconds" | "endSeconds">) {
  return invoke("open_lesson_player", {
    videoId,
    startSeconds: lesson.startSeconds,
    endSeconds: lesson.endSeconds,
  })
}

export function openYouTube(videoId: string, startSeconds: number) {
  const url = new URL("https://www.youtube.com/watch")
  url.searchParams.set("v", videoId)
  url.searchParams.set("t", String(Math.floor(startSeconds)))
  return openUrl(url.toString())
}
