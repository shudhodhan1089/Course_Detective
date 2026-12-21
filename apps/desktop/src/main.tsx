import { useEffect, useRef, useState, useSyncExternalStore } from "react"
import { createRoot } from "react-dom/client"
import { BookOpen, House, Plus, Route, Sun, SunDim, Trees, Wifi, WifiOff } from "lucide-react"
import "@fontsource-variable/inter/wght.css"
import "@fontsource-variable/manrope/wght.css"
import "@fontsource-variable/source-serif-4/wght.css"
import "./theme/forest.css"
import { Button } from "./components/ui"
import { CreateCourse } from "./features/create-course"
import { Dashboard, Library } from "./features/overview"
import { Workspace } from "./features/workspace"
import { Roadmaps } from "./features/roadmaps"
import { PrivacyGate, PrivacyLink } from "./features/privacy"
import { useLibrary } from "./stores/library"

type CourseOrigin = "dashboard" | "library" | "roadmaps"
type Screen = { kind: CourseOrigin } |
  { kind: "workspace"; id: string; from: "library" | "roadmaps"; initialLessonId?: string } |
  { kind: "create"; initialUrl: string; from: CourseOrigin }

function observeConnection(change: () => void) {
  window.addEventListener("online", change)
  window.addEventListener("offline", change)
  return () => {
    window.removeEventListener("online", change)
    window.removeEventListener("offline", change)
  }
}

function App() {
  const [screen, setScreen] = useState<Screen>({ kind: "dashboard" })
  const [light, setLight] = useState(() => window.localStorage.getItem("forest-journey-theme") === "light")
  const online = useSyncExternalStore(observeConnection, () => navigator.onLine)
  const load = useLibrary((state) => state.load)
  const main = useRef<HTMLElement>(null)
  const previous = useRef<Screen>(screen)

  useEffect(() => { void load() }, [load])
  useEffect(() => {
    document.documentElement.dataset.theme = light ? "light" : "dim"
    window.localStorage.setItem("forest-journey-theme", light ? "light" : "dim")
  }, [light])
  useEffect(() => {
    if (previous.current !== screen) main.current?.focus()
    previous.current = screen
  }, [screen])

  const showLibrary = () => setScreen({ kind: "library" })
  const showCourse = (id: string) => setScreen({
    kind: "workspace",
    id,
    from: screen.kind === "roadmaps" || (screen.kind === "create" && screen.from === "roadmaps") ? "roadmaps" : "library",
  })
  const showCreate = (initialUrl = "") => setScreen({
    kind: "create",
    initialUrl,
    from: screen.kind === "dashboard" || screen.kind === "roadmaps" ? screen.kind : "library",
  })

  return (
    <div className="app-shell">
      <a className="skip-link" href="#main">Skip to content</a>
      <aside className="sidebar">
        <button className="brand" type="button" onClick={() => setScreen({ kind: "dashboard" })}>
          <span className="brand-mark"><Trees size={22} aria-hidden /></span>
          <span>CourseDetective</span>
        </button>
        <nav aria-label="Main navigation">
          <button type="button" aria-current={screen.kind === "dashboard" ? "page" : undefined} onClick={() => setScreen({ kind: "dashboard" })}><House size={18} aria-hidden /> Dashboard</button>
          <button type="button" aria-current={screen.kind === "library" || (screen.kind === "workspace" && screen.from === "library") ? "page" : undefined} onClick={showLibrary}><BookOpen size={18} aria-hidden /> Library</button>
          <button type="button" aria-current={screen.kind === "roadmaps" || (screen.kind === "workspace" && screen.from === "roadmaps") ? "page" : undefined} onClick={() => setScreen({ kind: "roadmaps" })}><Route size={18} aria-hidden /> Roadmaps</button>
          <Button variant="secondary" className="sidebar-create" aria-current={screen.kind === "create" ? "page" : undefined} onClick={() => showCreate()}><Plus size={18} aria-hidden /> New course</Button>
        </nav>
        <div className="sidebar-footer">
          <PrivacyLink />
          <Button variant="ghost" onClick={() => setLight(!light)} aria-label={light ? "Switch to Forest dim" : "Switch to Forest light"}>
            {light ? <SunDim size={17} aria-hidden /> : <Sun size={17} aria-hidden />}
            <span>Forest {light ? "light" : "dim"}</span>
          </Button>
          <div className="connection" role="status">
            {online ? <Wifi size={17} aria-hidden /> : <WifiOff size={17} aria-hidden />}
            <span>{online ? "On this device" : "Offline"}</span>
          </div>
        </div>
      </aside>
      <main className="main-content" id="main" ref={main} tabIndex={-1}>
        {screen.kind === "dashboard" && <Dashboard onOpen={showCourse} onAdd={showCreate} onLibrary={showLibrary} />}
        {screen.kind === "library" && <Library onOpen={showCourse} onAdd={showCreate} />}
        {screen.kind === "roadmaps" && <Roadmaps onOpen={showCourse} onAdd={showCreate} />}
        {screen.kind === "create" && <CreateCourse initialUrl={screen.initialUrl} online={online} onBack={() => setScreen({ kind: screen.from })} onCreated={showCourse} />}
        {screen.kind === "workspace" && <Workspace key={`${screen.id}:${screen.initialLessonId ?? ""}`} id={screen.id} initialLessonId={screen.initialLessonId}
          onOpenDraft={(id, lessonId) => setScreen({ kind: "workspace", id, from: screen.from, initialLessonId: lessonId })}
          backLabel={screen.from === "roadmaps" ? "Back to roadmaps" : "Back to library"}
          onBack={() => setScreen({ kind: screen.from })} onDeleted={() => setScreen({ kind: screen.from })} online={online} />}
      </main>
    </div>
  )
}

const root = document.getElementById("root")
if (!root) throw new Error("Missing application mount point")
createRoot(root).render(<PrivacyGate><App /></PrivacyGate>)
