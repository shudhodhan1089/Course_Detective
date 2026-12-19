import { useEffect, useRef, useState } from "react"
import type { FormEvent } from "react"
import { invoke } from "@tauri-apps/api/core"
import { ArrowDown, ArrowUp, Plus, X } from "lucide-react"
import { Button, CourseProgress, EmptyState } from "../components/ui"
import { describeError, useLibrary } from "../stores/library"
import type { CourseSummary } from "../stores/library"
import "../theme/roadmaps.css"

interface RoadmapEntry {
  courseId: string
  prerequisites: string[]
}

interface RoadmapItem extends RoadmapEntry {
  title: string
  lessonCount: number
  completedLessons: number
}

interface Roadmap {
  id: string
  revision: number
  title: string
  items: RoadmapItem[]
}

interface RoadmapDraft {
  id: string
  revision: number | null
  title: string
  items: RoadmapEntry[]
}

export function Roadmaps({ onOpen, onAdd }: { onOpen: (id: string) => void; onAdd: () => void }) {
  const courses = useLibrary((state) => state.courses)
  const libraryStatus = useLibrary((state) => state.status)
  const [roadmaps, setRoadmaps] = useState<Roadmap[]>()
  const [editing, setEditing] = useState<RoadmapDraft>()
  const [removing, setRemoving] = useState<Roadmap>()
  const [retry, setRetry] = useState(0)
  const [busy, setBusy] = useState(false)
  const [issue, setIssue] = useState("")
  const pending = useRef(false)

  useEffect(() => {
    let active = true
    void invoke<Roadmap[]>("list_roadmaps").then(
      (saved) => { if (active) setRoadmaps(saved) },
      (error) => { if (active) setIssue(describeError(error, "Could not load your roadmaps.")) },
    )
    return () => { active = false }
  }, [retry])

  async function request(action: () => Promise<void>) {
    if (pending.current) return
    pending.current = true
    setBusy(true)
    setIssue("")
    try {
      await action()
    } catch (error) {
      setIssue(describeError(error, "Could not save your changes."))
    } finally {
      pending.current = false
      setBusy(false)
    }
  }

  function save(draft: RoadmapDraft) {
    void request(async () => {
      const saved = await invoke<Roadmap>("save_roadmap", { input: draft })
      setRoadmaps((current) => [saved, ...(current ?? []).filter(({ id }) => id !== saved.id)])
      setEditing(undefined)
    })
  }

  function remove(roadmap: Roadmap) {
    void request(async () => {
      await invoke("delete_roadmap", { id: roadmap.id, revision: roadmap.revision })
      setRoadmaps((current) => current?.filter(({ id }) => id !== roadmap.id))
      setRemoving(undefined)
    })
  }

  function edit(roadmap: Roadmap) {
    setIssue("")
    setEditing({ ...roadmap, items: roadmap.items.map(({ courseId, prerequisites }) => ({ courseId, prerequisites })) })
  }

  return (
    <>
      <div className="page-heading">
        <h1>Roadmaps</h1>
        {!!courses.length && !editing && !removing && (
          <Button disabled={busy || !roadmaps} onClick={() => {
            setIssue("")
            setEditing({ id: crypto.randomUUID(), revision: null, title: "", items: [] })
          }}><Plus size={17} aria-hidden /> New roadmap</Button>
        )}
      </div>
      {issue && (
        <div className="status-line" role="alert">{issue} <Button variant="secondary" disabled={busy} onClick={() => {
          setEditing(undefined)
          setRemoving(undefined)
          setRoadmaps(undefined)
          setIssue("")
          setRetry((value) => value + 1)
        }}>Reload roadmaps</Button></div>
      )}
      {!roadmaps && !issue && <p className="status-line" role="status">Opening your roadmaps…</p>}
      {editing && <RoadmapEditor key={editing.id} original={editing} courses={courses} busy={busy}
        onSave={save} onCancel={() => { setIssue(""); setEditing(undefined) }} />}
      {removing && (
        <section className="panel roadmap-card" aria-label="Delete roadmap">
          <h2>Delete {removing.title}?</h2>
          <p>The courses will remain in your library.</p>
          <div className="roadmap-actions">
            <Button variant="danger" disabled={busy} onClick={() => remove(removing)}>Confirm deletion</Button>
            <Button variant="secondary" disabled={busy} onClick={() => { setIssue(""); setRemoving(undefined) }}>Cancel</Button>
          </div>
        </section>
      )}
      {!editing && !removing && roadmaps?.length === 0 && libraryStatus === "ready" && (
        <EmptyState title="No roadmaps yet" action={courses.length === 0 && <Button onClick={onAdd}>Create a course</Button>}>
          Group courses into a study order and choose which courses a learner should finish first.
        </EmptyState>
      )}
      {!editing && !removing && roadmaps?.map((roadmap) => (
        <RoadmapCard key={roadmap.id} roadmap={roadmap} onOpen={onOpen} onEdit={() => edit(roadmap)}
          onDelete={() => { setIssue(""); setRemoving(roadmap) }} />
      ))}
    </>
  )
}

function RoadmapCard({ roadmap, onOpen, onEdit, onDelete }: {
  roadmap: Roadmap
  onOpen: (id: string) => void
  onEdit: () => void
  onDelete: () => void
}) {
  const courseById = new Map(roadmap.items.map((item) => [item.courseId, item]))
  const finished = new Set(roadmap.items.filter(({ lessonCount, completedLessons }) => lessonCount > 0 && completedLessons === lessonCount)
    .map(({ courseId }) => courseId))
  return (
    <section className="panel roadmap-card" aria-label={roadmap.title}>
      <div className="section-head">
        <h2>{roadmap.title}</h2>
        <div className="roadmap-actions">
          <Button variant="secondary" onClick={onEdit}>Edit roadmap</Button>
          <Button variant="ghost" onClick={onDelete}>Delete roadmap</Button>
        </div>
      </div>
      <p>{finished.size} of {roadmap.items.length} courses complete</p>
      {roadmap.items.length === 0 && <p>Add courses to this roadmap to begin.</p>}
      <ol className="roadmap-entries">
        {roadmap.items.map((item) => {
          const unmet = item.prerequisites.filter((id) => !finished.has(id))
          return (
            <li key={item.courseId}>
              <div className="roadmap-course">
                <div>
                  <h3>{item.title}</h3>
                  <CourseProgress course={item} />
                  {unmet.length > 0 && <p>Finish {unmet.map((id) => courseById.get(id)?.title).join(", ")} first.</p>}
                </div>
                <Button variant="secondary" disabled={unmet.length > 0} onClick={() => onOpen(item.courseId)}
                  aria-label={`Open ${item.title}`}>Open course</Button>
              </div>
            </li>
          )
        })}
      </ol>
    </section>
  )
}

function orderedMove(items: RoadmapEntry[], index: number, next: number) {
  if (next < 0 || next >= items.length) return null
  const reordered = items.slice()
  reordered[index] = items[next]
  reordered[next] = items[index]
  const seen = new Set<string>()
  for (const item of reordered) {
    if (!item.prerequisites.every((id) => seen.has(id))) return null
    seen.add(item.courseId)
  }
  return reordered
}

function RoadmapEditor({ original, courses, busy, onSave, onCancel }: {
  original: RoadmapDraft
  courses: CourseSummary[]
  busy: boolean
  onSave: (draft: RoadmapDraft) => void
  onCancel: () => void
}) {
  const [title, setTitle] = useState(original.title)
  const [items, setItems] = useState(original.items)
  const [courseId, setCourseId] = useState("")
  const used = new Set(items.map((item) => item.courseId))
  const choices = courses.filter(({ id }) => !used.has(id))
  const names = new Map(courses.map(({ id, title }) => [id, title]))

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (title.trim() && items.length && !busy) onSave({ ...original, title: title.trim(), items })
  }

  function addCourse() {
    if (!choices.some(({ id }) => id === courseId)) return
    setItems([...items, { courseId, prerequisites: [] }])
    setCourseId("")
  }

  function removeCourse(id: string) {
    setItems(items.filter((item) => item.courseId !== id).map((item) => ({
      ...item, prerequisites: item.prerequisites.filter((required) => required !== id),
    })))
  }

  function setRequired(id: string, required: string, checked: boolean) {
    setItems(items.map((item) => item.courseId === id ? {
      ...item, prerequisites: checked ? [...item.prerequisites, required] : item.prerequisites.filter((value) => value !== required),
    } : item))
  }

  return (
    <form onSubmit={submit}>
      <fieldset className="form-panel panel roadmap-editor" disabled={busy}>
        <legend>{original.revision === null ? "New roadmap" : "Edit roadmap"}</legend>
        <label>Roadmap name<input value={title} required maxLength={240} onChange={(event) => setTitle(event.target.value)} /></label>
        <div className="roadmap-add">
          <label>Choose a course
            <select value={courseId} onChange={(event) => setCourseId(event.target.value)} disabled={!choices.length}>
              <option value="">{choices.length ? "Select a course" : "No more courses"}</option>
              {choices.map(({ id, title, archived }) => <option key={id} value={id}>{title}{archived ? " (archived)" : ""}</option>)}
            </select>
          </label>
          <Button variant="secondary" disabled={!courseId} onClick={addCourse}><Plus size={16} aria-hidden /> Add course</Button>
        </div>
        <ol className="roadmap-entries">
          {items.map((item, index) => {
            const courseName = names.get(item.courseId) ?? "Removed course"
            const up = orderedMove(items, index, index - 1)
            const down = orderedMove(items, index, index + 1)
            return (
              <li key={item.courseId}>
                <div className="roadmap-course">
                  <strong>{courseName}</strong>
                  <div className="roadmap-actions">
                    <Button variant="ghost" aria-label={`Move ${courseName} up`} disabled={!up}
                      onClick={() => { if (up) setItems(up) }}><ArrowUp size={16} aria-hidden /></Button>
                    <Button variant="ghost" aria-label={`Move ${courseName} down`} disabled={!down}
                      onClick={() => { if (down) setItems(down) }}><ArrowDown size={16} aria-hidden /></Button>
                    <Button variant="ghost" aria-label={`Remove ${courseName}`}
                      onClick={() => removeCourse(item.courseId)}><X size={16} aria-hidden /></Button>
                  </div>
                </div>
                {index > 0 && (
                  <details className="roadmap-prerequisites">
                    <summary>Prerequisites for {courseName} ({item.prerequisites.length})</summary>
                    {items.slice(0, index).map(({ courseId: required }) => (
                      <label key={required}>
                        <input type="checkbox" checked={item.prerequisites.includes(required)}
                          onChange={(event) => setRequired(item.courseId, required, event.target.checked)} />
                        {names.get(required) ?? "Removed course"}
                      </label>
                    ))}
                  </details>
                )}
              </li>
            )
          })}
        </ol>
        <div className="roadmap-actions">
          <Button type="submit" disabled={!title.trim() || !items.length}>Save roadmap</Button>
          <Button variant="secondary" onClick={onCancel}>Cancel</Button>
        </div>
      </fieldset>
    </form>
  )
}
