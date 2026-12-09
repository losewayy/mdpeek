use std::path::{Path, PathBuf};
use gtk::{gdk, gio, prelude::*};
use tao::{platform::unix::WindowExtUnix, window::{Icon, Window}};

pub(crate) fn data_dir() -> Option<PathBuf> { None }
pub(crate) fn window_icon() -> Option<Icon> { None }

pub(crate) fn choose_file(window: &Window) -> Option<PathBuf> {
    let dialog = gtk::FileChooserNative::new(
        Some("Open Markdown"), Some(window.gtk_window()), gtk::FileChooserAction::Open,
        Some("Open"), Some("Cancel"),
    );
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Markdown / text"));
    for pattern in ["*.md", "*.markdown", "*.mdown", "*.mkd", "*.txt"] { filter.add_pattern(pattern); }
    dialog.add_filter(filter);
    let all = gtk::FileFilter::new();
    all.set_name(Some("All files"));
    all.add_pattern("*");
    dialog.add_filter(all);
    (dialog.run() == gtk::ResponseType::Accept).then(|| dialog.filename()).flatten()
}

pub(crate) fn shell_open(uri: &str) {
    if let Err(e) = gio::AppInfo::launch_default_for_uri(uri, None::<&gio::AppLaunchContext>) {
        eprintln!("Cannot open link: {e}");
    }
}

pub(crate) fn open_in_explorer(path: &Path) {
    if let Ok(path) = path.canonicalize() {
        if let Some(dir) = path.parent() { shell_open(gio::File::for_path(dir).uri().as_str()); }
    }
}

pub(crate) fn open_in_notepad(path: &Path) {
    if let Some(app) = gio::AppInfo::default_for_type("text/plain", false) {
        if let Err(e) = app.launch(&[gio::File::for_path(path)], None::<&gio::AppLaunchContext>) {
            eprintln!("Cannot open text editor: {e}");
        }
    } else { eprintln!("No default text editor is configured."); }
}

pub(crate) fn copy_to_clipboard(text: &str) {
    if let Some(display) = gdk::Display::default() {
        gtk::Clipboard::for_display(&display, &gdk::SELECTION_CLIPBOARD).set_text(text);
    }
}

pub(crate) fn register_app() { eprintln!("--register is Windows-only; Linux file associations are managed by your desktop."); }
pub(crate) fn unregister_app() { register_app(); }
