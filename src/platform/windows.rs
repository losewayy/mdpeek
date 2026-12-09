use std::{fs, path::{Path, PathBuf}};
use tao::window::{Icon, Window};
// 交给系统 shell 打开：http/https 走默认浏览器，磁盘路径走文件关联。
// 有意不用 `cmd /c start`——URL 里的 `&` `%` `^` 会被 cmd.exe 二次解析；
// 也不用 `explorer.exe`——它会把 `/xxx` 形状的参数当自己的开关。
#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        hwnd: *mut std::ffi::c_void,
        operation: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show_cmd: i32,
    ) -> *mut std::ffi::c_void;
}

pub(crate) fn shell_open(target: &str) {
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt};
    let wide: Vec<u16> = OsStr::new(target)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // 返回码 <= 32 表示失败，这里没什么可做的：链接打不开不该拖累预览器
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1, // SW_SHOWNORMAL
        );
    }
}

pub(crate) fn open_in_explorer(path: &Path) {
    let _ = std::process::Command::new("explorer.exe")
        .arg(format!("/select,{}", path.display()))
        .spawn();
}

pub(crate) fn copy_to_clipboard(text: &str) {
    if let Ok(mut c) = std::process::Command::new("clip.exe")
        .stdin(std::process::Stdio::piped())
        .spawn()
    {
        use std::io::Write;
        let _ = c.stdin.as_mut().map(|s| s.write_all(text.as_bytes()));
        let _ = c.wait();
    }
}

pub(crate) fn open_in_notepad(path: &Path) {
    let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
}


/// WebView2 默认把用户数据放在 exe 旁边（`mdpeek.exe.WebView2\`），
/// 装进 Program Files 这类只读目录就直接起不来，所以挪到 %LOCALAPPDATA%\mdpeek。
pub(crate) fn webview_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("mdpeek");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn reg(args: &[&str]) -> Result<(), String> {
    let out = std::process::Command::new("reg.exe")
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).to_string())
    }
}

pub(crate) fn register_app() {
    let exe = std::env::current_exe().unwrap().to_string_lossy().into_owned();
    let icon = format!("\"{}\",0", exe);
    let open = format!("\"{}\" \"%1\"", exe);
    let cmds: Vec<Vec<String>> = vec![
        vec!["add", r"HKCU\Software\Classes\mdpeek.md", "/ve", "/d", "Markdown Document", "/f"],
        vec!["add", r"HKCU\Software\Classes\mdpeek.md\DefaultIcon", "/ve", "/d", &icon, "/f"],
        vec!["add", r"HKCU\Software\Classes\mdpeek.md\shell\open\command", "/ve", "/d", &open, "/f"],
        vec!["add", r"HKCU\Software\Classes\.md\OpenWithProgids", "/v", "mdpeek.md", "/f"],
        vec!["add", r"HKCU\Software\Classes\.markdown\OpenWithProgids", "/v", "mdpeek.md", "/f"],
        vec!["add", r"HKCU\Software\Classes\Applications\mdpeek.exe\shell\open\command", "/ve", "/d", &open, "/f"],
        vec!["add", r"HKCU\Software\Classes\Applications\mdpeek.exe\SupportedTypes", "/v", ".md", "/f"],
        vec!["add", r"HKCU\Software\Classes\Applications\mdpeek.exe\SupportedTypes", "/v", ".markdown", "/f"],
        vec!["add", r"HKCU\Software\mdpeek\Capabilities", "/v", "ApplicationName", "/d", "mdpeek", "/f"],
        vec!["add", r"HKCU\Software\mdpeek\Capabilities", "/v", "ApplicationDescription", "/d", "Tiny Markdown viewer", "/f"],
        vec!["add", r"HKCU\Software\mdpeek\Capabilities\FileAssociations", "/v", ".md", "/d", "mdpeek.md", "/f"],
        vec!["add", r"HKCU\Software\mdpeek\Capabilities\FileAssociations", "/v", ".markdown", "/d", "mdpeek.md", "/f"],
        vec!["add", r"HKCU\Software\RegisteredApplications", "/v", "mdpeek", "/d", r"SOFTWARE\mdpeek\Capabilities", "/f"],
    ]
    .into_iter()
    .map(|v| v.into_iter().map(String::from).collect())
    .collect();
    for c in &cmds {
        let refs: Vec<&str> = c.iter().map(String::as_str).collect();
        if let Err(e) = reg(&refs) {
            eprintln!("reg {} failed: {}", c[1], e);
        }
    }
    println!("registered mdpeek for .md/.markdown (HKCU)");
}

pub(crate) fn unregister_app() {
    for key in [
        r"HKCU\Software\Classes\mdpeek.md",
        r"HKCU\Software\Classes\Applications\mdpeek.exe",
        r"HKCU\Software\mdpeek",
    ] {
        let _ = reg(&["delete", key, "/f"]);
    }
    for (key, val) in [
        (r"HKCU\Software\Classes\.md\OpenWithProgids", "mdpeek.md"),
        (r"HKCU\Software\Classes\.markdown\OpenWithProgids", "mdpeek.md"),
        (r"HKCU\Software\RegisteredApplications", "mdpeek"),
    ] {
        let _ = reg(&["delete", key, "/v", val, "/f"]);
    }
    println!("unregistered mdpeek");
}


/// 窗口图标取自 exe 内嵌资源：build.rs 用 winres 把 assets/mdpeek.ico 写成资源 ID 1。
/// tao 不会自动继承 exe 图标——不显式设置的话，标题栏只能拿到 Windows 通用默认图标。
pub(crate) fn window_icon() -> Option<Icon> {
    use tao::platform::windows::IconExtWindows;
    Icon::from_resource(1, None).ok()
}


pub(crate) fn choose_file(window: &Window) -> Option<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use tao::platform::windows::WindowExtWindows;
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut file = vec![0u16; 32768];
    let filter: Vec<u16> = "Markdown and text\0*.md;*.markdown;*.mdown;*.mkd;*.txt\0All files\0*.*\0\0".encode_utf16().collect();
    let mut dialog = OPENFILENAMEW::default();
    dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    dialog.hwndOwner = window.hwnd() as _;
    dialog.lpstrFile = file.as_mut_ptr();
    dialog.nMaxFile = file.len() as u32;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    // The backing buffers remain alive throughout the modal native dialog.
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 { return None; }
    Some(OsString::from_wide(&file[..file.iter().position(|&w| w == 0)?]).into())
}
pub(crate) fn data_dir() -> Option<PathBuf> { Some(webview_data_dir()) }
