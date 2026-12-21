import { useRef, useState, type ReactNode } from "react"
import { openUrl } from "@tauri-apps/plugin-opener"
import { Button } from "../components/ui"

const acceptanceKey = "coursedetective-privacy-version"
const policyVersion = "2026-12-20"
const youtubeTerms = "https://www.youtube.com/t/terms"
const googlePrivacy = "https://www.google.com/policies/privacy"

function PrivacyPolicy() {
  const [error, setError] = useState("")

  function openPolicy(url: string) {
    setError("")
    void openUrl(url).catch(() => setError("Could not open the page. Copy the link into your browser."))
  }

  return (
    <div className="privacy-copy">
      <p>CourseDetective uses YouTube API Services for public video metadata and embedded playback. By using CourseDetective, you agree to the {" "}
        <a href={youtubeTerms} onClick={(event) => { event.preventDefault(); openPolicy(youtubeTerms) }}>YouTube Terms of Service</a>.
      </p>
      <p>Automatic lookup sends the video ID to CourseDetective’s Supabase service, which requests public title, channel and duration from YouTube. YouTube serves the embedded player and may show ads. It can receive device and playback information and use cookies or similar storage. See the {" "}
        <a href={googlePrivacy} onClick={(event) => { event.preventDefault(); openPolicy(googlePrivacy) }}>Google Privacy Policy</a>.
      </p>
      {error && <p className="error-message" role="alert">{error}</p>}
      <p>This device stores your acceptance, course links, chapter times, captions, notes, flashcards, results and progress. You can delete a course from your library. Deleting it from CourseDetective does not delete anything on YouTube.</p>
      <p>Cloud accounts use Supabase Auth and an email provider for confirmation. Optional sync sends notes and completion to Supabase. When you request cloud AI, CourseDetective sends the consented source details, questions and relevant captions or YouTube video windows to its cloud backend and Google Gemini. Google may use unpaid Gemini inputs and outputs to improve its products. Use material you have permission to share and leave personal, sensitive and confidential material out of cloud AI.</p>
      <p>Cloud accounts and their private CourseDetective cloud data expire after 30 days of inactivity. Use <strong>Delete cloud account</strong> in the app to request removal sooner. Your local learning material stays on this device.</p>
    </div>
  )
}

export function PrivacyGate({ children }: { children: ReactNode }) {
  const [accepted, setAccepted] = useState(() => localStorage.getItem(acceptanceKey) === policyVersion)
  if (accepted) return children

  return (
    <main className="main-content privacy-start">
      <section className="panel privacy-card" aria-labelledby="privacy-welcome-title">
        <h1 id="privacy-welcome-title">CourseDetective privacy and terms</h1>
        <PrivacyPolicy />
        <Button onClick={() => {
          localStorage.setItem(acceptanceKey, policyVersion)
          setAccepted(true)
        }}>Agree and continue</Button>
      </section>
    </main>
  )
}

export function PrivacyLink() {
  const dialog = useRef<HTMLDialogElement>(null)
  return (
    <>
      <Button variant="ghost" onClick={() => dialog.current?.showModal()}>Privacy and terms</Button>
      <dialog ref={dialog} className="panel confirm-dialog privacy-dialog" aria-labelledby="privacy-title">
        <h2 id="privacy-title">Privacy and terms</h2>
        <PrivacyPolicy />
        <form method="dialog" className="dialog-actions"><Button type="submit">Close</Button></form>
      </dialog>
    </>
  )
}
