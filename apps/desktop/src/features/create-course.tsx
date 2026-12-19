import { useEffect, useRef, useState } from "react"
import type { FormEvent } from "react"
import { invoke } from "@tauri-apps/api/core"
import { ArrowLeft, FileText, Plus, X } from "lucide-react"
import { Button, formatTime, parseTime } from "../components/ui"
import { describeError, useLibrary } from "../stores/library"
import { chapterCounts, chapterRanges, splitChapterEnds, timestampMs } from "./chapter-split"
import type { ChapterCount } from "./chapter-split"
import { chooseCaptionFile } from "./caption-file"

interface DraftChapter {
  id: number
  title: string
  start: string
  end: string
}

type ChapterMode = "duration" | "manual" | "captions"

interface SourceMetadata {
  durationSeconds: number
  title: string
  creator: string
}

function timeInput(ms: number) {
  const seconds = formatTime(Math.floor(ms / 1000))
  const fraction = ms % 1000
  return fraction === 0 ? seconds : `${seconds}.${String(fraction).padStart(3, "0")}`
}

function hasVideoUrl(value: string) {
  try {
    const url = new URL(value)
    return url.protocol === "https:" &&
      (["youtube.com", "www.youtube.com", "m.youtube.com"].includes(url.hostname)
        ? (url.pathname === "/watch" && Boolean(url.searchParams.get("v"))) || url.pathname.startsWith("/shorts/")
        : url.hostname === "youtu.be" && url.pathname.length > 1)
  } catch {
    return false
  }
}

export function CreateCourse({ initialUrl, online, onBack, onCreated }: {
  initialUrl: string
  online: boolean
  onBack: () => void
  onCreated: (id: string) => void
}) {
  const [url, setUrl] = useState(initialUrl)
  const [title, setTitle] = useState("")
  const [creator, setCreator] = useState("")
  const [chapters, setChapters] = useState<DraftChapter[]>([{ id: 1, title: "", start: "0:00", end: "" }])
  const [mode, setMode] = useState<ChapterMode>(() => hasVideoUrl(initialUrl) ? "duration" : "manual")
  const [lookup, setLookup] = useState<{ url: string; result: SourceMetadata | null }>()
  const [durationEdit, setDurationEdit] = useState<string>()
  const [count, setCount] = useState<ChapterCount>(3)
  const [splitEdits, setSplitEdits] = useState<{ titles: string[]; ends: string[] }>()
  const [captionPath, setCaptionPath] = useState<string>()
  const [error, setError] = useState("")
  const [saving, setSaving] = useState(false)
  const nextId = useRef(2)
  const busy = useRef(false)
  const pickedMode = useRef(false)
  const add = useLibrary((state) => state.add)
  const sourceUrl = url.trim()
  const lookupEnabled = online && mode === "duration" && hasVideoUrl(sourceUrl)
  const currentLookup = lookup?.url === sourceUrl ? lookup : undefined
  const metadata = currentLookup?.result
  const durationText = durationEdit ?? (metadata ? timeInput(timestampMs(metadata.durationSeconds)) : "")
  const durationMs = timestampMs(parseTime(durationText))
  const presetEnds = splitChapterEnds(durationMs, count)
  const split = splitEdits ?? {
    titles: presetEnds.map((_, index) => `Chapter ${index + 1}`),
    ends: presetEnds.map(timeInput),
  }
  const planFromCaptions = mode === "captions"

  useEffect(() => {
    if (!lookupEnabled) return
    let current = true
    const timer = window.setTimeout(() => {
      void invoke<SourceMetadata | null>("lookup_source_metadata", { youtubeUrl: sourceUrl }).then(
        (result) => { if (current) setLookup({ url: sourceUrl, result }) },
        () => { if (current) setLookup({ url: sourceUrl, result: null }) },
      )
    }, 450)
    return () => {
      current = false
      window.clearTimeout(timer)
    }
  }, [lookupEnabled, sourceUrl])

  function changeUrl(value: string) {
    setUrl(value)
    if (value.trim() !== sourceUrl) {
      setLookup(undefined)
      setDurationEdit(undefined)
      setSplitEdits(undefined)
    }
    if (!pickedMode.current && hasVideoUrl(value)) setMode("duration")
  }

  function chooseMode(value: ChapterMode) {
    pickedMode.current = true
    setMode(value)
    setError("")
  }

  function editSplit(field: "titles" | "ends", index: number, value: string) {
    setDurationEdit(durationText)
    setSplitEdits({ ...split, [field]: split[field].map((previous, at) => at === index ? value : previous) })
  }

  function changeChapter(id: number, part: Partial<DraftChapter>) {
    pickedMode.current = true
    setChapters((current) => current.map((chapter) => chapter.id === id ? { ...chapter, ...part } : chapter))
  }

  function addChapter() {
    pickedMode.current = true
    const id = nextId.current++
    setChapters((current) => [...current, { id, title: "", start: current.at(-1)?.end ?? "", end: "" }])
  }

  async function chooseCaption() {
    setError("")
    try {
      const path = await chooseCaptionFile()
      if (path) setCaptionPath(path)
    } catch (issue) {
      setError(describeError(issue, "Could not open the file picker."))
    }
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (busy.current) return
    const ranges = mode === "duration"
      ? chapterRanges(split.ends.map((end) => timestampMs(parseTime(end))), durationMs)
      : null
    const normalized = mode === "duration" ? (ranges ?? []).map((range, index) => ({
      ...range, title: split.titles[index].trim(),
    })) : planFromCaptions ? [] : chapters.map((chapter) => ({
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
    if (mode === "duration" && !ranges) {
      setError("Enter the video duration and keep each chapter end after its start.")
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
          <label>YouTube URL<input type="url" required value={url} onChange={(event) => changeUrl(event.target.value)} placeholder="https://www.youtube.com/watch?v=…" /></label>
          {metadata && <p className="field-hint">YouTube · {metadata.title} by {metadata.creator}</p>}
          <div className="field-grid">
            <label>Course title<input required value={title} onChange={(event) => setTitle(event.target.value)} placeholder={metadata?.title} /></label>
            <label>Creator or channel<input required value={creator} onChange={(event) => setCreator(event.target.value)} placeholder={metadata?.creator} /></label>
          </div>
        </fieldset>
        <fieldset className="form-panel panel" disabled={saving}>
          <legend>Chapters</legend>
          <div className="caption-actions">
            <Button variant={mode === "duration" ? "primary" : "secondary"} aria-pressed={mode === "duration"} onClick={() => chooseMode("duration")}>Split by duration</Button>
            <Button variant={mode === "manual" ? "primary" : "secondary"} aria-pressed={mode === "manual"} onClick={() => chooseMode("manual")}>Enter times</Button>
            <Button variant={mode === "captions" ? "primary" : "secondary"} aria-pressed={mode === "captions"} onClick={() => chooseMode("captions")}>Plan from captions</Button>
          </div>
          {planFromCaptions ? (
            <p className="field-hint">Create chapter windows from the caption file on this device. You can queue a draft for each chapter after import.</p>
          ) : mode === "duration" ? (
            <>
              {lookupEnabled && !currentLookup && <p className="field-hint" role="status">Looking up the video duration…</p>}
              {(!lookupEnabled || currentLookup?.result === null) && !metadata && (
                <p className="field-hint">You can enter the duration yourself when video details are unavailable.</p>
              )}
              <label>Video duration<input required value={durationText} placeholder="3:00:00"
                onChange={(event) => { setDurationEdit(event.target.value); setSplitEdits(undefined) }} /></label>
              {durationMs >= 3000 && (
                <div className="caption-actions" role="group" aria-label="Chapter count">
                  {chapterCounts.map((amount) => (
                    <Button key={amount} variant={count === amount ? "primary" : "secondary"} aria-pressed={count === amount}
                      disabled={durationMs < amount * 1000}
                      onClick={() => {
                        if (count !== amount) { setCount(amount); setSplitEdits(undefined); setError("") }
                      }}>
                      {amount} × {durationMs % (amount * 1000) !== 0 && "about "}{formatTime(Math.round(durationMs / amount / 1000))}
                    </Button>
                  ))}
                </div>
              )}
              {Number.isFinite(durationMs) && durationMs < count * 1000 && (
                <p className="field-hint">Choose fewer chapters or use Enter times for a short video.</p>
              )}
              {presetEnds.length > 0 && <>
                <p className="field-hint">Edit the chapter names and end times. Each end time is the start of the next chapter.</p>
                {split.ends.map((end, index) => (
                  <div className="chapter-row" key={index}>
                    <label>{`Chapter ${index + 1} title`}<input required value={split.titles[index]}
                      onChange={(event) => editSplit("titles", index, event.target.value)} /></label>
                    <label>Start<input aria-label={`Chapter ${index + 1} start`} readOnly value={split.ends[index - 1] ?? "0:00"} /></label>
                    <label>End<input aria-label={`Chapter ${index + 1} end`} required value={end}
                      readOnly={index === split.ends.length - 1}
                      onChange={(event) => editSplit("ends", index, event.target.value)} /></label>
                  </div>
                ))}
              </>}
            </>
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
