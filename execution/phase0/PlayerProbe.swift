import AppKit
import WebKit

@MainActor
final class PlayerProbe: NSObject, NSApplicationDelegate, WKScriptMessageHandler, WKUIDelegate, WKNavigationDelegate {
    private let html: String
    private let origin: URL
    private let fallback: URL
    private let automatic: Bool
    private var window: NSWindow?

    init(html: String, origin: URL, fallback: URL, automatic: Bool) {
        self.html = html
        self.origin = origin
        self.fallback = fallback
        self.automatic = automatic
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        if automatic { configuration.mediaTypesRequiringUserActionForPlayback = [] }
        configuration.userContentController.add(self, name: "probe")
        let webView = WKWebView(frame: .zero, configuration: configuration)
        webView.uiDelegate = self
        webView.navigationDelegate = self

        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 780, height: 620),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        self.window = window
        window.minSize = NSSize(width: 288, height: 260)
        window.title = "CousreDetective playback probe"
        window.contentView = webView
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate()
        webView.loadHTMLString(html, baseURL: origin)
        let webKitVersion = Bundle(for: WKWebView.self).infoDictionary?["CFBundleVersion"] as? String ?? "unknown"
        print("WKWEBVIEW_STARTED \(ProcessInfo.processInfo.operatingSystemVersionString) WebKit \(webKitVersion)")
        fflush(stdout)
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.frameInfo.isMainFrame, let status = message.body as? String else { return }
        print(status)
        fflush(stdout)
        guard automatic else { return }
        if status == "PLAYER_READY" {
            startWhenVisible(deadline: ProcessInfo.processInfo.systemUptime + 10)
        } else if status.hasPrefix("SEGMENT_PASS") {
            NSApp.terminate(nil)
        } else if status.contains("ERROR") || status.contains("TIMEOUT")
                    || status == "PLAYBACK_BLOCKED" || status.hasPrefix("SEGMENT_FAIL") {
            exit(1)
        }
    }

    private func startWhenVisible(deadline: TimeInterval) {
        if let window, window.isOnActiveSpace, window.occlusionState.contains(.visible),
           let webView = window.contentView as? WKWebView {
            webView.evaluateJavaScript("startVisibleProbe()") { [weak self] result, error in
                if error != nil || (result as? Bool) != true {
                    self?.waitForVisibility(deadline: deadline)
                }
            }
        } else {
            waitForVisibility(deadline: deadline)
        }
    }

    private func waitForVisibility(deadline: TimeInterval) {
        guard ProcessInfo.processInfo.systemUptime < deadline else {
            print("PLAYBACK_WINDOW_NOT_VISIBLE")
            fflush(stdout)
            exit(1)
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in
            self?.startWhenVisible(deadline: deadline)
        }
    }

    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
                 for navigationAction: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        if navigationAction.navigationType == .linkActivated && navigationAction.request.url == fallback {
            print(NSWorkspace.shared.open(fallback) ? "FALLBACK_OPEN_REQUESTED" : "FALLBACK_OPEN_FAILED")
            fflush(stdout)
        }
        return nil
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        print("WEB_CONTENT_PROCESS_TERMINATED")
        fflush(stdout)
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
}

@main
struct Main {
    @MainActor
    static func main() throws {
        let arguments = CommandLine.arguments.dropFirst()
        let videoID = arguments.first(where: { $0 != "--automatic" }) ?? "M7lc1UVf-VE"
        guard videoID.range(of: #"\A[A-Za-z0-9_-]{11}\z"#, options: .regularExpression) != nil,
              let bundleID = Bundle.main.bundleIdentifier,
              let origin = URL(string: "https://\(bundleID.lowercased())"),
              let playerFile = Bundle.main.url(forResource: "player", withExtension: "html"),
              let fallback = URL(string: "https://www.youtube.com/watch?v=\(videoID)&t=15s") else {
            fatalError("Run the bundled probe with a valid YouTube video ID.")
        }

        let html = try String(contentsOf: playerFile, encoding: .utf8)
            .replacingOccurrences(of: "VIDEO_ID", with: videoID)
            .replacingOccurrences(of: "PLAYER_ORIGIN", with: origin.absoluteString)

        let application = NSApplication.shared
        let probe = PlayerProbe(html: html, origin: origin, fallback: fallback,
                                automatic: arguments.contains("--automatic"))
        application.delegate = probe
        application.setActivationPolicy(.regular)
        application.run()
    }
}
