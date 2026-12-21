#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::{sync::mpsc, time::Duration};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use tauri::{
    webview::{NewWindowResponse, PlatformWebview},
    Manager, WebviewUrl, WebviewWindowBuilder,
};
use tauri::{AppHandle, Url};

#[cfg(any(target_os = "macos", target_os = "windows"))]
const PLAYER_LABEL: &str = "player";
const INVALID_SEGMENT: &str = "The lesson has an invalid YouTube video or timestamp.";
#[cfg(any(target_os = "macos", target_os = "windows"))]
const PLAYER_UNAVAILABLE: &str =
    "The desktop player could not open. Open the lesson on YouTube from the course workspace.";

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn local_player_page(url: &Url, origin: &url::Origin) -> bool {
    url.as_str() == "about:blank"
        || (url.origin() == *origin && matches!(url.path(), "/" | "/player.html"))
}

fn lesson_page(
    app_identifier: &str,
    video_id: &str,
    start_seconds: f64,
    end_seconds: f64,
) -> Result<Url, String> {
    if video_id.len() != 11
        || !video_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        || !start_seconds.is_finite()
        || !end_seconds.is_finite()
        || start_seconds < 0.0
        || start_seconds >= end_seconds
    {
        return Err(INVALID_SEGMENT.into());
    }

    let identifier = app_identifier.to_ascii_lowercase();
    let mut page = Url::parse(&format!("https://{identifier}/player.html"))
        .ok()
        .filter(|page| {
            page.host_str() == Some(identifier.as_str()) && page.path() == "/player.html"
        })
        .ok_or_else(|| "The application identifier is invalid.".to_owned())?;
    page.query_pairs_mut()
        .append_pair("v", video_id)
        .append_pair("start", &start_seconds.to_string())
        .append_pair("end", &end_seconds.to_string());
    Ok(page)
}

#[tauri::command]
pub async fn open_lesson_player(
    app: AppHandle,
    video_id: String,
    start_seconds: f64,
    end_seconds: f64,
) -> Result<(), String> {
    let page = lesson_page(
        &app.config().identifier,
        &video_id,
        start_seconds,
        end_seconds,
    )?;
    if !crate::source_metadata::allows_embedded_playback(&video_id).await {
        return Err("In-app playback is unavailable for this video. Choose Open YouTube to watch it in your browser.".to_owned());
    }
    open_player(app, page).await
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
async fn open_player(app: AppHandle, page: Url) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let assets = player_assets(&app)?;
    let window = match app.get_webview_window(PLAYER_LABEL) {
        Some(window) => window,
        None => {
            let builder = WebviewWindowBuilder::new(
                &app,
                PLAYER_LABEL,
                WebviewUrl::CustomProtocol("about:blank".parse().expect("static blank URL")),
            )
            .title("CourseDetective — Lesson video")
            .inner_size(780.0, 580.0)
            .min_inner_size(288.0, 300.0)
            .visible(false)
            .incognito(true)
            .devtools(false)
            .disable_drag_drop_handler()
            .general_autofill_enabled(false)
            .on_new_window(|_, _| NewWindowResponse::Deny)
            .on_download(|_, _| false);
            #[cfg(target_os = "windows")]
            let builder = {
                let origin = page.origin();
                builder.on_navigation(move |url| local_player_page(url, &origin))
            };
            builder.build().map_err(|_| PLAYER_UNAVAILABLE.to_owned())?
        }
    };

    let (sender, result) = mpsc::channel();
    window
        .with_webview(move |platform| {
            let outcome = load_player(
                platform,
                &page,
                #[cfg(target_os = "windows")]
                &assets,
            );
            let _ = sender.send(outcome);
        })
        .map_err(|_| PLAYER_UNAVAILABLE.to_owned())?;
    let loaded = tauri::async_runtime::spawn_blocking(move || {
        result
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or(Err(PLAYER_UNAVAILABLE))
    })
    .await
    .ok()
    .and_then(Result::ok)
    .is_some();

    if !loaded {
        let _ = window.close();
        return Err(PLAYER_UNAVAILABLE.into());
    }
    window
        .show()
        .and_then(|()| window.set_focus())
        .map_err(|_| PLAYER_UNAVAILABLE.to_owned())
}

#[cfg(target_os = "macos")]
fn load_player(platform: PlatformWebview, page: &Url) -> Result<(), &'static str> {
    use objc2_foundation::{NSString, NSURL};
    use objc2_web_kit::{WKUserContentController, WKWebView};

    let html = include_str!("../assets/player/player.html").replace(
        "name=\"player-page\" content=\"\"",
        &format!(
            "name=\"player-page\" content=\"{}\"",
            page.as_str().replace('&', "&amp;")
        ),
    );
    let base_url =
        NSURL::URLWithString(&NSString::from_str(page.as_str())).ok_or(PLAYER_UNAVAILABLE)?;

    // Tauri provides these platform objects on the UI thread and owns their lifetimes.
    unsafe {
        let content_controller = &*platform.controller().cast::<WKUserContentController>();
        content_controller.removeAllUserScripts();
        content_controller.removeScriptMessageHandlerForName(&NSString::from_str("ipc"));
        let view = &*platform.inner().cast::<WKWebView>();
        macos_navigation::install(view, page.origin())?;
        view.loadHTMLString_baseURL(&NSString::from_str(&html), Some(&base_url))
            .ok_or(PLAYER_UNAVAILABLE)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
mod macos_navigation {
    use super::{local_player_page, Url, PLAYER_UNAVAILABLE};
    use block2::Block;
    use objc2::{
        define_class,
        ffi::{objc_setAssociatedObject, OBJC_ASSOCIATION_RETAIN_NONATOMIC},
        msg_send,
        rc::Retained,
        runtime::{NSObject, ProtocolObject},
        DefinedClass, MainThreadMarker, MainThreadOnly,
    };
    use objc2_foundation::NSObjectProtocol;
    use objc2_web_kit::{
        WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationResponse,
        WKNavigationResponsePolicy, WKWebView,
    };

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = url::Origin]
        struct PlayerNavigationDelegate;

        unsafe impl NSObjectProtocol for PlayerNavigationDelegate {}

        unsafe impl WKNavigationDelegate for PlayerNavigationDelegate {
            #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
            fn decide_request(
                &self,
                _view: &WKWebView,
                action: &WKNavigationAction,
                decide: &Block<dyn Fn(WKNavigationActionPolicy)>,
            ) {
                // Wry's generic hook does not expose the target frame. Keep
                // the main document local while YouTube loads its own frames.
                let allow = unsafe {
                    let target = action.targetFrame();
                    let url = action
                        .request()
                        .URL()
                        .and_then(|url| url.absoluteString())
                        .and_then(|url| Url::parse(&url.to_string()).ok());
                    let requests_download = action
                        .respondsToSelector(objc2::sel!(shouldPerformDownload))
                        && action.shouldPerformDownload();

                    !requests_download
                        && target.zip(url).is_some_and(|(target, url)| {
                            if target.isMainFrame() {
                                local_player_page(&url, self.ivars())
                            } else {
                                url.scheme() == "https" || url.as_str() == "about:blank"
                            }
                        })
                };
                decide.call((if allow {
                    WKNavigationActionPolicy::Allow
                } else {
                    WKNavigationActionPolicy::Cancel
                },));
            }

            #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
            fn decide_response(
                &self,
                _view: &WKWebView,
                response: &WKNavigationResponse,
                decide: &Block<dyn Fn(WKNavigationResponsePolicy)>,
            ) {
                let allow = unsafe { response.canShowMIMEType() };
                decide.call((if allow {
                    WKNavigationResponsePolicy::Allow
                } else {
                    WKNavigationResponsePolicy::Cancel
                },));
            }
        }
    );

    pub(super) fn install(view: &WKWebView, origin: url::Origin) -> Result<(), &'static str> {
        static DELEGATE_KEY: u8 = 0;
        let main_thread = MainThreadMarker::new().ok_or(PLAYER_UNAVAILABLE)?;
        let delegate = main_thread
            .alloc::<PlayerNavigationDelegate>()
            .set_ivars(origin);
        // The delegate property is weak. The webview owns the strong association
        // and releases it when the window closes.
        unsafe {
            let delegate: Retained<PlayerNavigationDelegate> = msg_send![super(delegate), init];
            objc_setAssociatedObject(
                (view as *const WKWebView).cast_mut().cast(),
                std::ptr::from_ref(&DELEGATE_KEY).cast(),
                Retained::as_ptr(&delegate).cast_mut().cast(),
                OBJC_ASSOCIATION_RETAIN_NONATOMIC,
            );
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
fn player_assets(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    const ASSET: &str = "assets/player/player.html";
    let bundled = app
        .path()
        .resolve(ASSET, tauri::path::BaseDirectory::Resource)
        .ok()
        .filter(|path| path.is_file());
    let player_file = if cfg!(debug_assertions) && bundled.is_none() {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(ASSET)
    } else {
        bundled.ok_or(PLAYER_UNAVAILABLE)?
    };
    if !player_file.is_file() {
        return Err(PLAYER_UNAVAILABLE.into());
    }
    player_file
        .parent()
        .map(std::path::Path::to_path_buf)
        .ok_or_else(|| PLAYER_UNAVAILABLE.to_owned())
}

#[cfg(target_os = "windows")]
fn load_player(
    platform: PlatformWebview,
    page: &Url,
    assets: &std::path::Path,
) -> Result<(), &'static str> {
    use std::os::windows::ffi::OsStrExt;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_3, COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY,
    };
    use windows_core::{Interface, PCWSTR};

    let host = page.host_str().ok_or(PLAYER_UNAVAILABLE)?;
    let host: Vec<u16> = host.encode_utf16().chain([0]).collect();
    let folder: Vec<u16> = assets.as_os_str().encode_wide().chain([0]).collect();
    let address: Vec<u16> = page.as_str().encode_utf16().chain([0]).collect();

    // COM handles and their UTF-16 arguments are used on the owning webview thread.
    unsafe {
        (|| -> windows_core::Result<()> {
            let view = platform.controller().CoreWebView2()?;
            let settings = view.Settings()?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetIsWebMessageEnabled(false)?;
            let mapping: ICoreWebView2_3 = view.cast()?;
            mapping.SetVirtualHostNameToFolderMapping(
                PCWSTR(host.as_ptr()),
                PCWSTR(folder.as_ptr()),
                COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY,
            )?;
            view.Navigate(PCWSTR(address.as_ptr()))
        })()
        .map_err(|_| PLAYER_UNAVAILABLE)
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
async fn open_player(_app: AppHandle, _page: Url) -> Result<(), String> {
    Err("The desktop player is available on macOS and Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::{lesson_page, INVALID_SEGMENT};

    #[test]
    fn creates_a_page_on_the_installed_application_origin() {
        let url = lesson_page("com.example.CousreDetective", "M7lc1UVf-VE", 15.25, 25.5)
            .expect("valid lesson");
        assert_eq!(
            url.as_str(),
            "https://com.example.cousredetective/player.html?v=M7lc1UVf-VE&start=15.25&end=25.5"
        );
    }

    #[test]
    fn rejects_other_urls_and_invalid_ranges() {
        let id = "M7lc1UVf-VE";
        for (video, start, end) in [
            ("https://www.youtube.com/watch?v=M7lc1UVf-VE", 0.0, 15.0),
            ("M7lc1UVf/VE", 0.0, 15.0),
            (id, -1.0, 15.0),
            (id, 15.0, 15.0),
            (id, 15.0, 10.0),
            (id, f64::NAN, 15.0),
            (id, 0.0, f64::INFINITY),
        ] {
            assert_eq!(
                lesson_page("com.example.cousredetective", video, start, end),
                Err(INVALID_SEGMENT.into())
            );
        }
    }
}
