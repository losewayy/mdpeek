// release 构建使用 GUI 子系统，否则双击时会弹出一个控制台黑框；
// debug 构建保留控制台，方便看 println! / panic 输出
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::{
    borrow::Cow,
    fs,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

use base64::Engine;
use notify::{RecursiveMode, Watcher};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Window, WindowBuilder},
};
use wry::{
    http::Request, http::Response, NewWindowResponse, WebContext, WebView, WebViewBuilder,

};

mod platform;
use platform::{choose_file, copy_to_clipboard, open_in_explorer, open_in_notepad, shell_open};

#[cfg(windows)]
use wry::WebViewBuilderExtWindows;
#[cfg(target_os = "linux")]
use {tao::platform::unix::WindowExtUnix, wry::WebViewBuilderExtUnix};

const INDEX: &[u8] = include_bytes!("../assets/index.html");
const MARKED: &[u8] = include_bytes!("../assets/marked.min.js");
const HIGHLIGHT: &[u8] = include_bytes!("../assets/highlight.min.js");
const MERMAID: &[u8] = include_bytes!("../assets/mermaid.min.js");


fn asset(path: &str) -> Option<(&'static [u8], &'static str)> {
    Some(match path {
        "/" | "/index.html" => (INDEX, "text/html; charset=utf-8"),
        "/assets/marked.min.js" => (MARKED, "text/javascript"),
        "/assets/highlight.min.js" => (HIGHLIGHT, "text/javascript"),
        "/assets/mermaid.min.js" => (MERMAID, "text/javascript"),

        _ => return None,
    })
}

#[derive(Debug)]
enum UserEvent {
    PageReady,
    OpenDialog,
    OpenPath(PathBuf),
    Reload,
    OpenExplorer,
    CopyPath,
    CopySource,
    EditNotepad,
    ToggleOnTop,
    Refocus,
    Save(String),
    /// 预览器里点到不该由自己承载的链接，交给系统默认程序打开
    OpenUrl(String),
    /// 编辑器缓冲区是否有未保存改动，用来防止拖入新文件时换掉保存目标
    EditorDirty(bool),
    /// 用户在确认框里选了「放弃改动，切过去」
    DropContinue,
    /// 用户在确认框里选了「算了」
    DropCancel,
}

/// 页面用假的 origin 承载（见 `with_url`），页面自身和页内锚点都落在这个 origin 下。
#[cfg(windows)]
const APP_ORIGIN: &str = "http://mdpeek.localhost";
#[cfg(target_os = "linux")]
const APP_ORIGIN: &str = "mdpeek://localhost";

fn app_url(raw: &str) -> Option<url::Url> {
    let url = url::Url::parse(raw).ok()?;
    let (scheme, host) = APP_ORIGIN.split_once("://")?;
    (url.scheme() == scheme && url.host_str() == Some(host) && url.port().is_none()
        && url.username().is_empty() && url.password().is_none()).then_some(url)
}

fn valid_asset_request(uri: &wry::http::Uri) -> bool {
    // WebView2 can deliver the mapped HTTP origin to the protocol handler; WebKit uses the scheme URL.
    (uri.scheme_str() == Some("mdpeek") && uri.authority().map(|a| a.as_str()) == Some("localhost"))
        || app_url(&uri.to_string()).is_some()
}

fn is_self_navigation(raw: &str) -> bool {
    app_url(raw).is_some_and(|u| matches!(u.path(), "" | "/" | "/index.html"))
}

// Resolve after canonicalization: absolute paths, ../ and symlinks cannot expose
// arbitrary files outside the active document's directory.
fn within_dir(path: &Path, dir: &Path) -> Option<PathBuf> {
    let root = dir.canonicalize().ok()?;
    let path = root.join(path).canonicalize().ok()?;
    (path.starts_with(&root) && path.is_file()).then_some(path)
}

fn resolve_local(raw: &str, dir: Option<&Path>) -> Option<PathBuf> {
    let url = app_url(raw)?;
    within_dir(Path::new(&percent_decode(url.path().trim_start_matches('/'))), dir?)
}

fn is_document(path: &Path) -> bool {
    path.extension().and_then(|x| x.to_str()).is_some_and(|x|
        ["md", "markdown", "mdown", "mkd", "txt"].iter().any(|e| x.eq_ignore_ascii_case(e)))
}

fn external_web(raw: &str) -> bool {
    app_url(raw).is_none() && url::Url::parse(raw).is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "mailto"))
}

/// 当前文档所在目录（绝对路径），相对图片按它解析；拖拽换文件时更新。
static DOC_DIR: LazyLock<Mutex<Option<PathBuf>>> = LazyLock::new(|| Mutex::new(None));

/// Windows 的 `canonicalize()` 返回 `\\?\` 开头的长路径（UNC 则是 `\\?\UNC\`）。
/// 这个前缀不是给 URL 和显示用的——`file:///` + `\\?\F:\...` 拼出来的 base
/// 浏览器根本不认，相对图片会算歪，所以只留普通形式。
fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy().into_owned();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p
    }
}

fn set_doc_dir(path: &Path) {
    // 只传了文件名（"x.md"）时 parent() 是空串，落回工作目录
    let base = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .and_then(|p| p.canonicalize().ok())
        .map(strip_verbatim)
        .or_else(|| std::env::current_dir().ok().map(strip_verbatim));
    *DOC_DIR.lock().unwrap() = base;
}

fn doc_dir() -> Option<PathBuf> {
    DOC_DIR.lock().unwrap().clone()
}

/// 只认图片扩展名：渲染出来的页面能执行 Markdown 里的原始 HTML，
/// 若什么类型都照单全收，就等于顺手给页面开了一个读任意本地文件的洞。
fn image_mime(path: &str) -> Option<&'static str> {
    match Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => Some("image/png"),
        Some("jpg" | "jpeg") => Some("image/jpeg"),
        Some("gif") => Some("image/gif"),
        Some("webp") => Some("image/webp"),
        Some("svg") => Some("image/svg+xml"),
        Some("bmp") => Some("image/bmp"),
        Some("avif") => Some("image/avif"),
        Some("ico") => Some("image/x-icon"),
        _ => None,
    }
}

fn doc_asset(url_path: &str, query: Option<&str>) -> Option<(Vec<u8>, &'static str)> {
    let dir = doc_dir()?;
    let target = if url_path == "/__file" {
        PathBuf::from(percent_decode(query?.strip_prefix("p=")?))
    } else {
        PathBuf::from(percent_decode(url_path.strip_prefix('/')?))
    };
    image_mime(target.to_str()?)?;
    let file = within_dir(&target, &dir)?;
    let mime = image_mime(file.to_str()?)?;
    fs::read(file).ok().map(|bytes| (bytes, mime))
}

fn hex_val(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// 只解 `%XX`；路径里的 `+` 是字面量，不按空格处理。
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        // 全程按字节走：`%` 后面可能直接跟一个多字节字符，
        // 用 &s[i+1..i+3] 切会切在字符中间 panic
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(hi), Some(lo)) = (hex_val(b[i + 1]), hex_val(b[i + 2])) {
                out.push(hi << 4 | lo);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 先写同目录的临时文件，再整体替换目标。
/// 直接 `fs::write` 是先截断再写，写到一半失败（磁盘满、进程被杀）原文件就废了。
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::{fs::OpenOptions, io::{ErrorKind, Write}, sync::atomic::{AtomicU64, Ordering}};
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    // Editor saves must keep a selected symlink and must never follow someone else's temp file.
    let target = match path.canonicalize() {
        Ok(p) => p,
        Err(e) if e.kind() == ErrorKind::NotFound => path.to_owned(),
        Err(e) => return Err(e),
    };
    let dir = target.parent().unwrap_or(Path::new("."));
    let (tmp, mut file) = loop {
        let n = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".mdpeek-{}-{n}.tmp", std::process::id()));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)] {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let result = (|| {
        file.write_all(bytes)?;
        #[cfg(unix)]
        if let Ok(meta) = target.metadata() { file.set_permissions(meta.permissions())?; }
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, target)
    })();
    if result.is_err() { let _ = fs::remove_file(&tmp); }
    result
}

fn load_and_render(webview: &WebView, window: &Window, path: &Path) {
    set_doc_dir(path);
    match fs::read(path) {
        Ok(bytes) => {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
            let raw_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let js_name = raw_name.escape_default();
            let dir = doc_dir().unwrap_or_default();
            let dir = dir.to_string_lossy();
            let js_dir = dir.escape_default();
            let _ = webview.evaluate_script(&format!("render('{b64}', '{js_name}', '{js_dir}')"));
            window.set_title(&format!("mdpeek - {}", raw_name));
        }
        Err(e) => {
            let _ = webview.evaluate_script(&format!(
                "document.getElementById('content').textContent='{}'",
                e.to_string().escape_default()
            ));
        }
    }
}

fn main() {
    let arg1 = std::env::args_os().nth(1);
    match arg1.as_deref().and_then(|a| a.to_str()) {
        Some("--register") => return platform::register_app(),
        Some("--unregister") => return platform::unregister_app(),
        _ => {}
    }
    let mut current_file = arg1.map(PathBuf::from);

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy: EventLoopProxy<UserEvent> = event_loop.create_proxy();
    let refocus_proxy: EventLoopProxy<UserEvent> = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title("mdpeek")
        .with_inner_size(tao::dpi::LogicalSize::new(1000.0, 800.0))
        .with_window_icon(platform::window_icon())
        .build(&event_loop)
        .expect("create window");

    let ipc_proxy = proxy.clone();
    let nav_proxy = proxy.clone();
    let new_window_proxy = proxy.clone();
    let mut web_context = WebContext::new(platform::data_dir());
    let drop_proxy = proxy.clone();
    let url = format!("{APP_ORIGIN}/");
    let builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_url(&url)
        // WebView2 默认自己吃掉 Ctrl+O/T/R/P 等浏览器加速键，快捷键永远到不了页面。
        // 关掉之后 Ctrl+ 组合键才归我们处理（Ctrl+C/V/X/A 属于编辑操作，不受影响）。
        ;
    #[cfg(windows)]
    let builder = builder.with_default_context_menus(false).with_browser_accelerator_keys(false);
    let builder = builder
        // 普通单击（以及页内跳转的链接）都走这里：只有指向页面自身的导航放行，
        // 其余取消掉并外抛给系统，预览器自己绝不跳去别处。
        .with_navigation_handler(move |url| {
            if is_self_navigation(&url) {
                return true;
            }
            let _ = nav_proxy.send_event(UserEvent::OpenUrl(url));
            false
        })
        // Ctrl+单击 / 中键 / target="_blank" 在 WebView2 里是新窗口请求，不走上面的导航回调
        .with_new_window_req_handler(move |url, _features| {
            let _ = new_window_proxy.send_event(UserEvent::OpenUrl(url));
            NewWindowResponse::Deny
        })
        .with_drag_drop_handler(move |ev| {
            if let wry::DragDropEvent::Drop { paths, .. } = ev {
                if let Some(path) = paths.into_iter().find(|p| p.is_file() && is_document(p)) {
                    let _ = drop_proxy.send_event(UserEvent::OpenPath(path));
                }
            }
            true
        })
        .with_custom_protocol("mdpeek".into(), move |_id, req: Request<Vec<u8>>| {
            if !valid_asset_request(req.uri()) {
                return Response::builder().status(403).body(Cow::Borrowed(&b""[..])).unwrap();
            }
            let path = req.uri().path();
            // 先查内嵌资源，其余当文档目录下的相对路径读盘（图片）
            let (body, mime): (Cow<'static, [u8]>, &'static str) = match asset(path) {
                Some((body, mime)) => (Cow::Borrowed(body), mime),
                None => match doc_asset(path, req.uri().query()) {
                    Some((bytes, mime)) => (Cow::Owned(bytes), mime),
                    None => {
                        return Response::builder()
                            .status(404)
                            .body(Cow::Borrowed(&b""[..]))
                            .unwrap();
                    }
                },
            };
            Response::builder()
                .header("content-type", mime)
                .header("cache-control", "no-store")
                .header("x-content-type-options", "nosniff")
                .header("content-security-policy", "frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'")
                .body(body)
                .unwrap()
        })
        .with_ipc_handler(move |req| {
            if !is_self_navigation(&req.uri().to_string()) { return; }
            let body = req.body();
            // 编辑器保存：正文以 "save:" 前缀整体带过来，不走命令名查表
            if let Some(text) = body.strip_prefix("save:") {
                let _ = ipc_proxy.send_event(UserEvent::Save(text.to_string()));
                return;
            }
            // 编辑器的脏状态同步过来，拖入新文件时要靠它决定能不能换保存目标
            if let Some(flag) = body.strip_prefix("dirty:") {
                let _ = ipc_proxy.send_event(UserEvent::EditorDirty(flag == "1"));
                return;
            }
            let ev = match body.as_str() {
                "open-file" => Some(UserEvent::OpenDialog),
                "ready" => Some(UserEvent::PageReady),
                "reload" => Some(UserEvent::Reload),
                "open-explorer" => Some(UserEvent::OpenExplorer),
                "copy-path" => Some(UserEvent::CopyPath),
                "copy-source" => Some(UserEvent::CopySource),
                "edit-notepad" => Some(UserEvent::EditNotepad),
                "toggle-ontop" => Some(UserEvent::ToggleOnTop),
                "drop-continue" => Some(UserEvent::DropContinue),
                "drop-cancel" => Some(UserEvent::DropCancel),
                _ => None,
            };
            if let Some(ev) = ev {
                let _ = ipc_proxy.send_event(ev);
            }
        });
    #[cfg(windows)]
    let webview = builder.build(&window);
    #[cfg(target_os = "linux")]
    let webview = builder.build_gtk(window.default_vbox().expect("GTK content box"));
    let webview = webview.expect("create webview");

    // watch the file's parent dir so editor atomic-saves (replace) are seen;
    // rebuilt whenever the current file changes (e.g. after drag & drop)
    let mut _watcher: Option<notify::RecommendedWatcher> = None;
    let mut on_top = false;
    // 启动兜底：从 Explorer 双击启动时，本进程可能抢不到前台，
    // 键盘事件就进不了 webview（鼠标右键不受影响，所以表现成"只有右键能用"）。
    // 只在整个生命周期里一次都没拿到过焦点时才补抢，避免把用户切走的窗口抢回来。
    let mut ever_focused = false;
    let mut refocus_armed = false;
    // 编辑器脏状态 + 等待用户确认的拖入文件。切文件前必须看这两个：
    // 页面会拒绝覆盖未保存的缓冲区，Rust 侧要是照切 current_file，
    // 接着按 Ctrl+S 就会把旧正文写进新文件。
    let mut editor_dirty = false;
    let mut pending_drop: Option<PathBuf> = None;
    let open_proxy = proxy.clone();
    let setup_watch = move |path: &Path, watcher: &mut Option<notify::RecommendedWatcher>| {
        *watcher = None;
        let Ok(f) = path.canonicalize() else { return };
        let Some(parent) = f.parent().map(|p| p.to_path_buf()) else { return };
        let watch_proxy = proxy.clone();
        let queued = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let fname = f.file_name().map(|n| n.to_os_string());
        if let Ok(mut w) = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res {
                // Linux inotify also reports the reads performed by our own renderer.
                if !matches!(ev.kind, notify::EventKind::Create(_) | notify::EventKind::Modify(_) |
                    notify::EventKind::Remove(_) | notify::EventKind::Any) { return; }
                let hit = ev.paths.iter().any(|p| {
                    p.file_name()
                        .map(|n| Some(n.to_os_string()) == fname.clone())
                        .unwrap_or(false)
                });
                if hit && !queued.swap(true, std::sync::atomic::Ordering::AcqRel) {
                    // One read/render for an editor's write + rename + chmod burst.
                    let (signal, queued) = (watch_proxy.clone(), queued.clone());
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(70));
                        queued.store(false, std::sync::atomic::Ordering::Release);
                        let _ = signal.send_event(UserEvent::Reload);
                    });
                }
            }
        }) {
            if w.watch(&parent, RecursiveMode::NonRecursive).is_ok() {
                *watcher = Some(w);
            }
        }
    };
    if let Some(f) = current_file.clone() {
        setup_watch(&f, &mut _watcher);
    }

    event_loop.run(move |event, _elwt, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => *control_flow = ControlFlow::Exit,
                WindowEvent::Focused(true) => {
                    ever_focused = true;
                    let _ = webview.focus();
                }
                _ => {}
            },
            Event::UserEvent(ev) => match ev {
                UserEvent::OpenDialog => {
                    if let Some(path) = choose_file(&window) { let _ = open_proxy.send_event(UserEvent::OpenPath(path)); }
                }
                UserEvent::OpenPath(path) => {
                    if !path.is_file() { return; }
                    if editor_dirty {
                        pending_drop = Some(path);
                        let _ = webview.evaluate_script("mdpeekConfirmDrop()");
                    } else {
                        setup_watch(&path, &mut _watcher);
                        load_and_render(&webview, &window, &path);
                        current_file = Some(path);
                    }
                }
                UserEvent::PageReady => {
                    window.set_focus();
                    let _ = webview.focus();
                    if !refocus_armed {
                        refocus_armed = true;
                        let p = refocus_proxy.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(350));
                            let _ = p.send_event(UserEvent::Refocus);
                        });
                    }
                    if let Some(f) = current_file.clone() {
                        load_and_render(&webview, &window, &f);
                    }
                }
                UserEvent::Refocus => {
                    if !ever_focused {
                        window.set_focus();
                    }
                    let _ = webview.focus();
                }
                UserEvent::EditorDirty(v) => editor_dirty = v,
                UserEvent::DropContinue => {
                    if let Some(path) = pending_drop.take() {
                        current_file = Some(path.clone());
                        setup_watch(&path, &mut _watcher);
                        load_and_render(&webview, &window, &path);
                    }
                }
                UserEvent::DropCancel => {
                    pending_drop = None;
                    // 确认框会抢走焦点，还回来
                    let _ = webview.focus();
                }
                UserEvent::ToggleOnTop => {
                    on_top = !on_top;
                    window.set_always_on_top(on_top);
                }
                UserEvent::Save(text) => {
                    if let Some(f) = current_file.clone() {
                        match write_atomic(&f, text.as_bytes()) {
                            Ok(()) => {
                                let _ = webview.evaluate_script("mdpeekSaved(true, '')");
                            }
                            Err(e) => {
                                let msg = e.to_string();
                                let msg = msg.escape_default();
                                let _ = webview
                                    .evaluate_script(&format!("mdpeekSaved(false, '{}')", msg));
                            }
                        }
                    }
                }
                UserEvent::OpenUrl(url) => {
                    if let Some(path) = resolve_local(&url, doc_dir().as_deref()) {
                        if is_document(&path) { let _ = open_proxy.send_event(UserEvent::OpenPath(path)); }
                    } else if external_web(&url) {
                        shell_open(&url);
                    }
                }
                _ => {
                    if let Some(f) = current_file.clone() {
                        match ev {
                            UserEvent::OpenExplorer => open_in_explorer(&f),
                            UserEvent::CopyPath => copy_to_clipboard(&f.to_string_lossy()),
                            UserEvent::CopySource => {
                                if let Ok(bytes) = fs::read(&f) {
                                    copy_to_clipboard(&String::from_utf8_lossy(&bytes));
                                }
                            }
                            UserEvent::EditNotepad => open_in_notepad(&f),
                            _ => load_and_render(&webview, &window, &f),
                        }
                    }
                }
            },
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_app_document_can_navigate_inside() {
        for path in ["/", "/index.html", "/#heading", "/index.html?q=1"] {
            assert!(is_self_navigation(&format!("{APP_ORIGIN}{path}")));
        }
        for raw in [format!("{APP_ORIGIN}.other/"), format!("{APP_ORIGIN}/pic.png"),
                    format!("{APP_ORIGIN}@attacker.invalid/"), "https://outside.invalid/".into()] {
            assert!(!is_self_navigation(&raw));
        }
        assert!(external_web("https://example.org"));
        for url in ["javascript:bad", "file:///tmp/example", "data:text/html,example", "shell:probe"] {
            assert!(!external_web(url));
        }
    }

    #[test]
    fn only_real_application_origins_can_fetch_embedded_content() {
        assert!(valid_asset_request(&format!("{APP_ORIGIN}/assets/marked.min.js").parse().unwrap()));
        assert!(!valid_asset_request(&"mdpeek://other/inner.png".parse().unwrap()));
    }

    #[cfg(unix)]
    #[test]
    fn atomic_editor_save_preserves_symlink_and_private_mode() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = std::env::temp_dir().join(format!("mdpeek-save-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("private.md");
        fs::write(&target, b"old").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.join("alias.md");
        symlink(&target, &link).unwrap();
        write_atomic(&link, b"new").unwrap();
        assert!(link.is_symlink());
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(target.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn percent_decoding_handles_cjk_and_leaves_plus_alone() {
        assert_eq!(percent_decode("%E4%B8%AD%E6%96%87.md"), "中文.md");
        assert_eq!(percent_decode("a+b%20c.md"), "a+b c.md");
        // 坏转义按字面量保留，别把路径吃空
        assert_eq!(percent_decode("100%.md"), "100%.md");
        // `%` 后面直接跟多字节字符：按字节切才不会切在字符中间
        assert_eq!(percent_decode("中%中"), "中%中");
        assert_eq!(percent_decode("%E4%B8%AD%.png"), "中%.png");
    }

    #[test]
    fn only_images_are_served_from_disk() {
        // 非图片类型在读盘之前就被拒——这正是挡住"页面里存一段脚本读本地文件"的那道闸
        assert!(doc_asset("/secret.txt", None).is_none());
        assert!(doc_asset("/id_rsa", None).is_none());
        assert!(doc_asset("/notes.md", None).is_none());
        assert!(doc_asset("/", None).is_none());
        // ?p= 这条路上同样只认图片
        assert!(doc_asset("/__file", Some("p=C%3A%5CWindows%5Cwin.ini")).is_none());
    }

    #[test]
    fn rooted_relative_paths_cannot_escape_the_document_dir() {
        // 带盘符/根目录的相对路径会让 Path::join 丢掉文档目录，必须挡掉
        assert!(doc_asset("/C:/Windows/pic.png", None).is_none());
        assert!(doc_asset("//server/share/pic.png", None).is_none());
    }

    #[test]
    fn verbatim_prefix_is_stripped_before_going_to_the_page() {
        // 带 `\\?\` 的路径拼出来的 file:/// base 浏览器不认，相对图片会算歪
        assert_eq!(
            strip_verbatim(PathBuf::from(r"\\?\F:\projects\x")),
            PathBuf::from(r"F:\projects\x")
        );
        assert_eq!(
            strip_verbatim(PathBuf::from(r"\\?\UNC\server\share\x")),
            PathBuf::from(r"\\server\share\x")
        );
        assert_eq!(
            strip_verbatim(PathBuf::from(r"F:\projects\x")),
            PathBuf::from(r"F:\projects\x")
        );
    }

    #[test]
    fn images_resolve_against_the_document_dir() {
        let tmp = std::env::temp_dir().join("mdpeek-test-assets");
        let sub = tmp.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let png = [0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        fs::write(tmp.join("pic.png"), png).unwrap();
        fs::write(sub.join("inner.png"), png).unwrap();

        // Only the document tree is readable; unrelated parents are not.
        set_doc_dir(&sub.join("doc.md"));
        assert_eq!(
            doc_asset("/inner.png", None),
            Some((png.to_vec(), "image/png"))
        );
        assert!(doc_asset("/../pic.png", None).is_none());
        assert!(resolve_local(&format!("{APP_ORIGIN}/inner.png"), Some(&sub)).is_some());
        assert!(doc_asset("/missing.png", None).is_none());

        // 页面重写后的绝对路径（`../`、`C:\`、`file:///` 最终都走这条）
        let abs = sub.join("inner.png").to_string_lossy().into_owned();
        assert_eq!(
            doc_asset("/__file", Some(format!("p={}", abs).as_str())).map(|(_, m)| m),
            Some("image/png")
        );
        assert!(doc_asset("/__file", Some("p=")).is_none());

        let _ = fs::remove_dir_all(&tmp);
    }
}
