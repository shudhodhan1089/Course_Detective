import { useEffect, useRef, useState, useSyncExternalStore } from "react"
import { createRoot } from "react-dom/client"
import { BookOpen, House, Plus, Sun, SunDim, Trees, Wifi, WifiOff } from "lucide-react"
import "@fontsource-variable/inter/wght.css"
import "@fontsource-variable/manrope/wght.css"
import "@fontsource-variable/source-serif-4/wght.css"
import "./theme/forest.css"
import { Button } from "./components/ui"
import { CreateCourse } from "./features/create-course"
import { Dashboard, Library } from "./features/overview"
import { Workspace } from "./features/workspace"
import { useLibrary } from "./stores/library"

type Screen = { kind: "dashboard" } | { kind: "library" } |
  { kind: "workspace"; id: string } |
  { kind: "create"; initialUrl: string; from: "dashboard" | "library" }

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
  const showCourse = (id: string) => setScreen({ kind: "workspace", id })
  const showCreate = (initialUrl = "") => setScreen({
    kind: "create",
    initialUrl,
    from: screen.kind === "dashboard" ? "dashboard" : "library",
  })

  return (
    <div className="app-shell">
      <a className="skip-link" href="#main">Skip to content</a>
      <aside className="sidebar">
        <button className="brand" type="button" onClick={() => setScreen({ kind: "dashboard" })}>
          <span className="brand-mark"><Trees size={22} aria-hidden /></span>
          <span>CousreDetective</span>
        </button>
        <nav aria-label="Main navigation">
          <button type="button" aria-current={screen.kind === "dashboard" ? "page" : undefined} onClick={() => setScreen({ kind: "dashboard" })}><House size={18} aria-hidden /> Dashboard</button>
          <button type="button" aria-current={screen.kind === "library" || screen.kind === "workspace" ? "page" : undefined} onClick={showLibrary}><BookOpen size={18} aria-hidden /> Library</button>
          <Button variant="secondary" className="sidebar-create" aria-current={screen.kind === "create" ? "page" : undefined} onClick={() => showCreate()}><Plus size={18} aria-hidden /> New course</Button>
        </nav>
        <div className="sidebar-footer">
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
        {screen.kind === "create" && <CreateCourse initialUrl={screen.initialUrl} onBack={() => setScreen({ kind: screen.from })} onCreated={showCourse} />}
        {screen.kind === "workspace" && <Workspace key={screen.id} id={screen.id} onBack={showLibrary} onDeleted={showLibrary} online={online} />}
      </main>
    </div>
  )
}

const root = document.getElementById("root")
if (!root) throw new Error("Missing application mount point")
createRoot(root).render(<App />)
