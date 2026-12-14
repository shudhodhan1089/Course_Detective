import { useRef, useState } from "react"
import type { FormEvent } from "react"
import { open } from "@tauri-apps/plugin-dialog"
import { ArrowLeft, FileText, Plus, X } from "lucide-react"
import { Button } from "../components/ui"
import { describeError, useLibrary } from "../stores/library"

interface DraftChapter {
  id: number
  title: string
  start: string
  end: string
}

function parseTime(value: string) {
  const trimmed = value.trim()
  if (!/^\d+(?::[0-5]\d){0,2}(?:\.\d{1,3})?$/.test(trimmed)) return NaN
  return trimmed.split(":").reduce((total, part) => total * 60 + Number(part), 0)
}

export function CreateCourse({ initialUrl, onBack, onCreated }: {
  initialUrl: string
  onBack: () => void
  onCreated: (id: string) => void
}) {
  const [url, setUrl] = useState(initialUrl)
  const [title, setTitle] = useState("")
  const [creator, setCreator] = useState("")
  const [chapters, setChapters] = useState<DraftChapter[]>([{ id: 1, title: "", start: "0:00", end: "" }])
  const [planFromCaptions, setPlanFromCaptions] = useState(false)
  const [captionPath, setCaptionPath] = useState<string>()
  const [error, setError] = useState("")
  const [saving, setSaving] = useState(false)
  const nextId = useRef(2)
  const busy = useRef(false)
  const add = useLibrary((state) => state.add)

  function changeChapter(id: number, part: Partial<DraftChapter>) {
    setChapters((current) => current.map((chapter) => chapter.id === id ? { ...chapter, ...part } : chapter))
  }

  function addChapter() {
    const id = nextId.current++
    setChapters((current) => [...current, { id, title: "", start: current.at(-1)?.end ?? "", end: "" }])
  }

  async function chooseCaption() {
    setError("")
    try {
      const path = await open({ multiple: false, directory: false, filters: [{ name: "Captions", extensions: ["srt", "vtt"] }] })
      if (typeof path === "string") setCaptionPath(path)
    } catch (issue) {
      setError(describeError(issue, "Could not open the file picker."))
    }
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (busy.current) return
    const normalized = planFromCaptions ? [] : chapters.map((chapter) => ({
      title: chapter.title.trim(),
      startSeconds: parseTime(chapter.start),
      endSeconds: parseTime(chapter.end),
    }))
    const invalid = normalized.findIndex((chapter, index) => !chapter.title ||
      !Number.isFinite(chapter.startSeconds) || !Number.isFinite(chapter.endSeconds) ||
      chapter.endSeconds <= chapter.startSeconds || chapter.startSeconds < (normalized[index - 1]?.endSeconds ?? 0))
    if (!title.trim() || !creator.trim() || !url.trim()) {
      setError("Enter a YouTube URL, course title and creator.")
      return
    }
    if (planFromCaptions && !captionPath) {
      setError("Choose an SRT or WebVTT file to plan chapters from captions.")
      return
    }
    if (invalid >= 0) {
      setError(`Check chapter ${invalid + 1}. Enter a title and an end time after the start, without overlapping an earlier chapter.`)
      return
    }
    busy.current = true
    setError("")
    setSaving(true)
    try {
      const course = await add({ title: title.trim(), creator: creator.trim(), youtubeUrl: url.trim(), chapters: normalized, planFromCaptions, captionPath })
      onCreated(course.id)
    } catch (issue) {
      setError(describeError(issue, "Could not save this course."))
    } finally {
      setSaving(false)
      busy.current = false
    }
  }

  return (
    <>
      <Button variant="ghost" className="back-button" disabled={saving} onClick={onBack}><ArrowLeft size={17} aria-hidden /> Back</Button>
      <div className="page-heading"><div><h1>Create a course</h1><p>Add the original video and choose the sections you want to study.</p></div></div>
      <form className="create-form" onSubmit={submit}>
        <fieldset className="form-panel panel" disabled={saving}>
          <legend>Video source</legend>
          <label>YouTube URL<input type="url" required value={url} onChange={(event) => setUrl(event.target.value)} placeholder="https://www.youtube.com/watch?v=…" /></label>
          <div className="field-grid">
            <label>Course title<input required value={title} onChange={(event) => setTitle(event.target.value)} /></label>
            <label>Creator or channel<input required value={creator} onChange={(event) => setCreator(event.target.value)} /></label>
          </div>
        </fieldset>
        <fieldset className="form-panel panel" disabled={saving}>
          <legend>Chapters</legend>
          <div className="caption-actions">
            <Button variant={planFromCaptions ? "secondary" : "primary"} aria-pressed={!planFromCaptions} onClick={() => { setPlanFromCaptions(false); setError("") }}>Enter times</Button>
            <Button variant={planFromCaptions ? "primary" : "secondary"} aria-pressed={planFromCaptions} onClick={() => { setPlanFromCaptions(true); setError("") }}>Plan from captions</Button>
          </div>
          {planFromCaptions ? (
            <p className="field-hint">Create chapter windows from the caption file on this device. You can queue a draft for each chapter after import.</p>
          ) : (
            <>
              <p className="field-hint" id="time-format">Enter times in seconds, M:SS, or H:MM:SS. Add chapters in playback order.</p>
              {chapters.map((chapter, index) => (
                <div className="chapter-row" key={chapter.id}>
                  <label>{`Chapter ${index + 1} title`}<input value={chapter.title} required onChange={(event) => changeChapter(chapter.id, { title: event.target.value })} /></label>
                  <label>Start<input aria-label={`Chapter ${index + 1} start`} aria-describedby="time-format" required value={chapter.start} onChange={(event) => changeChapter(chapter.id, { start: event.target.value })} /></label>
                  <label>End<input aria-label={`Chapter ${index + 1} end`} aria-describedby="time-format" required value={chapter.end} onChange={(event) => changeChapter(chapter.id, { end: event.target.value })} placeholder="12:00" /></label>
                  {chapters.length > 1 && <Button variant="ghost" className="icon-button" aria-label={`Remove chapter ${index + 1}`} onClick={() => setChapters((current) => current.filter((item) => item.id !== chapter.id))}><X size={17} aria-hidden /></Button>}
                </div>
              ))}
              <Button variant="secondary" onClick={addChapter}><Plus size={17} aria-hidden /> Add chapter</Button>
            </>
          )}
        </fieldset>
        <fieldset className="form-panel panel" disabled={saving}>
          <legend>Captions <span className="optional">{planFromCaptions ? "Required" : "Optional"}</span></legend>
          <p className="field-hint">Import an SRT or WebVTT file you have permission to use. The text stays on this device.</p>
          <div className="caption-actions">
            <Button variant="secondary" onClick={() => void chooseCaption()}><FileText size={17} aria-hidden />{captionPath ? "Change file" : "Choose caption file"}</Button>
            {captionPath && <><span className="caption-filename">{captionPath.split(/[\\/]/).at(-1)}</span><Button variant="ghost" onClick={() => setCaptionPath(undefined)}>Remove</Button></>}
          </div>
        </fieldset>
        {error && <p className="error-message" role="alert">{error}</p>}
        <Button type="submit" disabled={saving}>{saving ? "Saving course…" : "Save course"}</Button>
      </form>
    </>
  )
}
