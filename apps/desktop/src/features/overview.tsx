import { useState } from "react"
import { ArrowRight, Clock3, Link2, Plus, Search } from "lucide-react"
import { Button, CourseCard, CourseProgress, EmptyState, SectionHead } from "../components/ui"
import { describeError, useLibrary } from "../stores/library"

interface CourseActions {
  onOpen: (id: string) => void
  onAdd: (url?: string) => void
}

function LoadStatus() {
  const { status, load } = useLibrary()
  if (status === "loading") return <p className="status-line" role="status">Opening your local library…</p>
  if (status === "error") {
    return <div className="status-line" role="alert">Could not open your local library. <Button variant="secondary" onClick={() => void load()}>Try again</Button></div>
  }
  return null
}

export function Dashboard({ onOpen, onAdd, onLibrary }: CourseActions & { onLibrary: () => void }) {
  const [url, setUrl] = useState("")
  const { courses, status } = useLibrary()
  const current = courses.find((course) => !course.archived && course.completedLessons > 0 && course.completedLessons < course.lessonCount)
  const recent = courses.filter((course) => !course.archived && course.id !== current?.id).slice(0, 6)

  return (
    <>
      <section className="hero" aria-labelledby="hero-title">
        <div className="hero-copy">
          <h1 id="hero-title">Videos are large and learning is a journey</h1>
          <p>Turn a YouTube video into a course you can study at your own pace.</p>
          <form className="hero-form" onSubmit={(event) => { event.preventDefault(); onAdd(url.trim()) }}>
            <Link2 size={19} aria-hidden />
            <input aria-label="YouTube URL" type="url" value={url} onChange={(event) => setUrl(event.target.value)} placeholder="Paste a YouTube URL" required />
            <Button type="submit">Create course <ArrowRight size={17} aria-hidden /></Button>
          </form>
        </div>
      </section>
      <LoadStatus />
      {status === "ready" && current && (
        <section>
          <SectionHead title="Continue learning" />
          <div className="continue-card panel">
            <div>
              <h3>{current.title}</h3>
              <p><Clock3 size={15} aria-hidden /> {Math.ceil(current.courseMinutes)} min total</p>
              <CourseProgress course={current} />
            </div>
            <Button onClick={() => onOpen(current.id)}>Resume course <ArrowRight size={16} aria-hidden /></Button>
          </div>
        </section>
      )}
      {status === "ready" && (
        <section>
          <SectionHead title="Recent courses" action="View library" onAction={onLibrary} />
          {recent.length ? (
            <div className="course-grid">{recent.map((course) => <CourseCard key={course.id} course={course} onOpen={() => onOpen(course.id)} />)}</div>
          ) : (
            <EmptyState title={current ? "No other recent courses" : "No courses yet"}>
              Add a YouTube source and your chapters to start your first course.
            </EmptyState>
          )}
        </section>
      )}
    </>
  )
}

type Filter = "active" | "pinned" | "archived"
const filters: { id: Filter; label: string }[] = [
  { id: "active", label: "Active" },
  { id: "pinned", label: "Pinned" },
  { id: "archived", label: "Archived" },
]

export function Library({ onOpen, onAdd }: CourseActions) {
  const [query, setQuery] = useState("")
  const [filter, setFilter] = useState<Filter>("active")
  const [importing, setImporting] = useState(false)
  const [importError, setImportError] = useState("")
  const { courses, status, importSyncLayout } = useLibrary()
  async function importLayout() {
    setImporting(true)
    setImportError("")
    try {
      const course = await importSyncLayout()
      if (course) onOpen(course.id)
    } catch (issue) {
      setImportError(describeError(issue, "Could not import the sync layout."))
    } finally {
      setImporting(false)
    }
  }
  const visible = courses.filter((course) => {
    const matchesFilter = filter === "archived" ? course.archived : !course.archived && (filter !== "pinned" || course.pinned)
    return matchesFilter && `${course.title} ${course.creator}`.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())
  })

  return (
    <>
      <div className="page-heading">
        <div><h1>Library</h1><p>Find your courses and pick up where you left off.</p></div>
        <div className="course-actions">
          <Button variant="secondary" disabled={importing} onClick={() => void importLayout()}>Import sync layout</Button>
          <Button onClick={() => onAdd()}><Plus size={17} aria-hidden /> New course</Button>
        </div>
      </div>
      {importError && <p className="error-message" role="alert">{importError}</p>}
      <div className="library-toolbar">
        <div className="filters" aria-label="Course status">{filters.map(({ id, label }) => (
          <Button key={id} variant={filter === id ? "secondary" : "ghost"} aria-pressed={filter === id} onClick={() => setFilter(id)}>{label}</Button>
        ))}</div>
        <label className="search-field"><Search size={18} aria-hidden /><input aria-label="Search courses" type="search" value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search courses" /></label>
      </div>
      <LoadStatus />
      {status === "ready" && (visible.length ? (
        <div className="course-grid">{visible.map((course) => <CourseCard key={course.id} course={course} onOpen={() => onOpen(course.id)} />)}</div>
      ) : (
        <EmptyState title={query.trim() ? "No matching courses" : `No ${filter} courses`}>
          {query.trim() ? "Try another title or creator." : filter === "active" ? "Create a course to add it to your library." : `${filter === "pinned" ? "Pinned" : "Archived"} courses will appear here.`}
        </EmptyState>
      ))}
    </>
  )
}
