import { open } from "@tauri-apps/plugin-dialog"

export async function chooseCaptionFile() {
  const path = await open({ multiple: false, directory: false, filters: [{ name: "Captions", extensions: ["srt", "vtt"] }] })
  return typeof path === "string" ? path : undefined
}
