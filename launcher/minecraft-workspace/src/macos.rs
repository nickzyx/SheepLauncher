pub(crate) mod dock_icon;
mod shortcuts;
pub use shortcuts::{GameShortcut, GameShortcuts};

use std::{
    ffi::{CString, c_void},
    fs,
    io::{self, Read, Write},
    os::unix::{ffi::OsStrExt, fs::PermissionsExt},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use async_channel::Receiver;
use block2::{Block, RcBlock};
use gpui::{
    App, Bounds, Image, ImageFormat, ImageSource, Pixels, Point, RenderImage, Size, Window,
    WindowBounds, WindowOptions, px, size,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tempfile::TempDir;

#[repr(u8)]
enum PaneResizeCursor {
    None = 0,
    Column = 1,
    Row = 2,
    UpLeftDownRight = 3,
    UpRightDownLeft = 4,
}

unsafe extern "C" {
    fn mw_bind_overview_window(view: *mut c_void);
    fn mw_copy_screenshots(paths: *const *const libc::c_char, count: usize, image: bool) -> bool;
    fn mw_set_backend_pid(pid: libc::pid_t);
    fn mw_set_tab_preview_bounds(x: f64, y: f64, width: f64, height: f64, radius: f64);
    fn mw_adjust_glass(blur: f32, saturation: f32, brightness: f32);
    fn mw_mask_game_blur(rects: *const [f32; 4], count: usize, top: f32, radius: f32);
    fn mw_pane_hint(
        text: *const libc::c_char,
        x: f64,
        y: f64,
        opacity: f32,
        bg: u32,
        text_color: u32,
        border: u32,
    ) -> bool;
    fn mw_configure_settings_window(
        view: *mut c_void,
        position_titlebar_buttons: bool,
        max_width: f64,
    );
    fn mw_prepare_settings_windows_for_shutdown();
    fn mw_reduce_motion() -> bool;
    fn mw_system_accent() -> u32;
    fn mw_system_light() -> bool;
    fn mw_overview_window_id() -> u32;
    fn mw_fit_overview_content(width: *mut f64, height: *mut f64, maximized: bool) -> bool;
    fn mw_frontmost_pid() -> libc::pid_t;
    fn mw_yield_to_game(pid: libc::pid_t);
    fn mw_fullscreen_chrome(tab_height: f64, hover: *mut bool, inset: *mut f64) -> bool;
    fn mw_minimize_fullscreen_window();
    fn mw_track_overview_geometry(selection_path: *const std::ffi::c_char, top_inset: f64) -> bool;
    fn mw_prepare_window_drag();
    fn mw_selection_changed(behind_palette: bool);
    fn mw_game_pane_is_visible(pid: libc::pid_t) -> bool;
    fn mw_pane_resize_cursor(cursor: PaneResizeCursor);
    fn mw_hovered_game_pane() -> libc::pid_t;
    fn mw_observe_pane_focus(callback: &Block<dyn Fn(libc::pid_t)>) -> *mut c_void;
    fn mw_stop_observing_pane_focus(observer: *mut c_void);
    fn mw_register_tabs_hotkey(binding: *const libc::c_char) -> bool;
    fn mw_focus_tabs();
    fn mw_keybindings_changed();
    fn notify_post(name: *const libc::c_char) -> u32;
    fn mw_pick_paths(
        view: *mut c_void,
        directory: *const libc::c_char,
        multiple: bool,
        choose_directory: bool,
        on_path: &Block<dyn Fn(*const libc::c_char)>,
    );
    fn mw_show_context_menu(
        view: *mut c_void,
        x: f32,
        y: f32,
        titles: *const *const std::ffi::c_char,
        enabled: *const bool,
        count: usize,
        checked: usize,
        on_select: &Block<dyn Fn(usize)>,
    );
}

fn native_view(window: &Window) -> Option<*mut c_void> {
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    Some(handle.ns_view.as_ptr())
}

pub fn copy_screenshots(paths: &[PathBuf], image: bool) -> bool {
    let Ok(strings) = paths
        .iter()
        .map(|path| CString::new(path.as_os_str().as_bytes()))
        .collect::<Result<Vec<_>, _>>()
    else {
        return false;
    };
    let pointers = strings.iter().map(|path| path.as_ptr()).collect::<Vec<_>>();
    unsafe { mw_copy_screenshots(pointers.as_ptr(), pointers.len(), image) }
}

pub fn bind_overview_window(window: &Window) {
    if let Some(view) = native_view(window) {
        unsafe { mw_bind_overview_window(view) };
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn accept_library_url_drops(window: &Window, cx: &App) {
    use gpui::{AppContext, ExternalPaths, FileDropEvent, PlatformInput, point};
    use std::{cell::RefCell, ffi::CStr};

    type UrlDropHandler = dyn Fn(u8, f64, f64, *const *const libc::c_char, usize) -> u8;
    unsafe extern "C" {
        fn mw_accept_library_url_drops(view: *mut c_void, handler: &Block<UrlDropHandler>);
    }

    let Some(view) = native_view(window) else {
        return;
    };
    let host = window.window_handle();
    let app = RefCell::new(cx.to_async());
    let handler = RcBlock::new(
        move |phase: u8, x: f64, y: f64, items: *const *const libc::c_char, count: usize| {
            let position = point(px(x as f32), px(y as f32));
            let event = match phase {
                0 => {
                    if count == 0 {
                        return 0;
                    }
                    let paths = unsafe { std::slice::from_raw_parts(items, count) }
                        .iter()
                        .map(|item| {
                            let bytes = unsafe { CStr::from_ptr(*item) }.to_bytes();
                            PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
                        })
                        .collect();
                    FileDropEvent::Entered {
                        position,
                        paths: ExternalPaths(paths),
                    }
                }
                1 => FileDropEvent::Pending { position },
                2 => FileDropEvent::Submit { position },
                _ => FileDropEvent::Exited,
            };
            let Ok(mut app) = app.try_borrow_mut() else {
                return 0;
            };
            app.update_window(host, |_, window, cx| {
                let result = window.dispatch_event(PlatformInput::FileDrop(event), cx);
                phase != 2 || !result.propagate
            })
            .unwrap_or(false) as u8
        },
    );
    unsafe { mw_accept_library_url_drops(view, &handler) };
}

pub(crate) fn set_tab_preview_bounds(bounds: gpui::Bounds<Pixels>, radius: Pixels) {
    unsafe {
        mw_set_tab_preview_bounds(
            bounds.left().to_f64(),
            bounds.top().to_f64(),
            bounds.size.width.to_f64(),
            bounds.size.height.to_f64(),
            radius.to_f64(),
        )
    }
}

pub(crate) fn clear_tab_preview() {
    unsafe { mw_set_tab_preview_bounds(0., 0., 0., 0., 0.) }
}

pub(crate) fn adjust_glass(blur: f32, saturation: f32, brightness: f32) {
    unsafe { mw_adjust_glass(blur, saturation, brightness) }
}

pub(crate) fn mask_game_blur(openings: &[[f32; 4]], top: f32, radius: f32) {
    unsafe { mw_mask_game_blur(openings.as_ptr(), openings.len(), top, radius) }
}

pub(crate) fn show_pane_hint(
    label: &str,
    anchor: Point<Pixels>,
    opacity: f32,
    colors: [gpui::Rgba; 3],
) -> bool {
    let Ok(label) = CString::new(label) else {
        return false;
    };
    let [bg, text, border] = colors.map(u32::from);
    unsafe {
        mw_pane_hint(
            label.as_ptr(),
            anchor.x.to_f64(),
            anchor.y.to_f64(),
            opacity,
            bg,
            text,
            border,
        )
    }
}

pub(crate) fn hide_pane_hint() {
    unsafe {
        mw_pane_hint(std::ptr::null(), 0., 0., 0., 0, 0, 0);
    }
}

const SETTINGS_MIN_WIDTH: f32 = 700.;
const SETTINGS_OPENING_WIDTH: f32 = 900.;
const SETTINGS_MAX_WIDTH: f64 = 1100.;

pub(crate) fn settings_window_options(
    opening_height: Pixels,
    minimum_height: Pixels,
    cx: &App,
) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(SETTINGS_OPENING_WIDTH), opening_height), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(SETTINGS_MIN_WIDTH), minimum_height)),
        ..Default::default()
    }
}

pub(crate) fn configure_settings_window(window: &Window) {
    configure_settings_window_chrome(window, false);
}

pub(crate) fn configure_positioned_settings_window(window: &Window) {
    configure_settings_window_chrome(window, true);
}

fn configure_settings_window_chrome(window: &Window, position_titlebar_buttons: bool) {
    if let Some(view) = native_view(window) {
        unsafe {
            mw_configure_settings_window(view, position_titlebar_buttons, SETTINGS_MAX_WIDTH)
        };
    }
}

pub(crate) fn prepare_settings_windows_for_shutdown() {
    unsafe { mw_prepare_settings_windows_for_shutdown() };
}

pub(crate) fn system_accent() -> Option<u32> {
    let color = unsafe { mw_system_accent() };
    (color <= 0xffffff).then_some(color)
}

pub(crate) fn system_light() -> bool {
    unsafe { mw_system_light() }
}

pub(crate) fn pick_files_in(
    window: &Window,
    directory: &Path,
    multiple: bool,
) -> io::Result<Receiver<Vec<PathBuf>>> {
    fs::create_dir_all(directory)?;
    pick_paths_in(window, directory, multiple, false)
}

pub(crate) fn pick_directory_in(
    window: &Window,
    directory: &Path,
) -> io::Result<Receiver<Vec<PathBuf>>> {
    pick_paths_in(window, directory, false, true)
}

fn pick_paths_in(
    window: &Window,
    directory: &Path,
    multiple: bool,
    choose_directory: bool,
) -> io::Result<Receiver<Vec<PathBuf>>> {
    let view = native_view(window).ok_or_else(|| io::Error::other("No active window."))?;
    let directory = CString::new(directory.as_os_str().as_bytes())?;
    let (send, receive) = async_channel::bounded(1);
    let paths = std::cell::RefCell::new(Vec::new());
    let on_path = RcBlock::new(move |path: *const libc::c_char| {
        if path.is_null() {
            let _ = send.try_send(paths.take());
        } else {
            let bytes = unsafe { std::ffi::CStr::from_ptr(path) }.to_bytes();
            paths
                .borrow_mut()
                .push(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)));
        }
    });
    unsafe {
        mw_pick_paths(
            view,
            directory.as_ptr(),
            multiple,
            choose_directory,
            &on_path,
        )
    }
    Ok(receive)
}

pub fn show_context_menu(
    window: &Window,
    at: Point<Pixels>,
    items: &[(&str, bool)],
) -> Option<Receiver<usize>> {
    show_checked_context_menu(window, at, items, None)
}

pub(crate) fn show_checked_context_menu(
    window: &Window,
    at: Point<Pixels>,
    items: &[(&str, bool)],
    checked: Option<usize>,
) -> Option<Receiver<usize>> {
    let view = native_view(window)?;
    let titles: Vec<_> = items
        .iter()
        .map(|(title, _)| CString::new(*title))
        .collect::<Result<_, _>>()
        .ok()?;
    let title_pointers: Vec<_> = titles.iter().map(|title| title.as_ptr()).collect();
    let enabled: Vec<_> = items.iter().map(|(_, enabled)| *enabled).collect();
    let (sender, selection) = async_channel::bounded(1);
    let on_select = RcBlock::new(move |index| {
        let _ = sender.try_send(index);
    });
    unsafe {
        mw_show_context_menu(
            view,
            at.x.into(),
            at.y.into(),
            title_pointers.as_ptr(),
            enabled.as_ptr(),
            items.len(),
            checked.unwrap_or(usize::MAX),
            &on_select,
        );
    }
    Some(selection)
}

pub fn fullscreen_chrome(tab_height: f32) -> Option<(bool, f32)> {
    let mut hover = false;
    let mut inset = 0.0;
    unsafe { mw_fullscreen_chrome(tab_height.into(), &mut hover, &mut inset) }
        .then_some((hover, inset as f32))
}

pub fn minimize_fullscreen_window() {
    unsafe { mw_minimize_fullscreen_window() }
}

pub fn reduce_motion() -> bool {
    unsafe { mw_reduce_motion() }
}

pub fn overview_window_id() -> u32 {
    unsafe { mw_overview_window_id() }
}

pub fn fit_overview_content(preferred: Option<[f32; 2]>) -> Option<Size<Pixels>> {
    let [width, height] = preferred.unwrap_or_default();
    let (mut width, mut height) = (f64::from(width), f64::from(height));
    unsafe { mw_fit_overview_content(&mut width, &mut height, preferred.is_none()) }
        .then_some(size(px(width as f32), px(height as f32)))
}

pub fn frontmost_pid() -> u32 {
    unsafe { mw_frontmost_pid() as u32 }
}

pub fn pane_resize_cursor(cursor: Option<gpui::CursorStyle>) {
    use gpui::CursorStyle;

    let cursor = match cursor {
        Some(CursorStyle::ResizeColumn) => PaneResizeCursor::Column,
        Some(CursorStyle::ResizeRow) => PaneResizeCursor::Row,
        Some(CursorStyle::ResizeUpLeftDownRight) => PaneResizeCursor::UpLeftDownRight,
        Some(CursorStyle::ResizeUpRightDownLeft) => PaneResizeCursor::UpRightDownLeft,
        _ => PaneResizeCursor::None,
    };
    unsafe { mw_pane_resize_cursor(cursor) }
}

pub fn hovered_game_pane() -> Option<u32> {
    let pid = unsafe { mw_hovered_game_pane() };
    (pid > 0).then_some(pid as u32)
}

pub fn yield_to_game(pid: u32) {
    unsafe { mw_yield_to_game(pid as libc::pid_t) }
}

pub(super) fn set_backend_pid(pid: Option<u32>) {
    let pid = pid
        .and_then(|pid| libc::pid_t::try_from(pid).ok())
        .unwrap_or(0);
    unsafe { mw_set_backend_pid(pid) };
}

pub fn track_overview_geometry(selection_path: &Path, top_inset: f32) -> bool {
    CString::new(selection_path.as_os_str().as_bytes())
        .is_ok_and(|path| unsafe { mw_track_overview_geometry(path.as_ptr(), top_inset.into()) })
}

pub fn prepare_window_drag() {
    unsafe { mw_prepare_window_drag() }
}

pub fn register_tabs_hotkey(binding: Option<&str>) -> bool {
    match binding {
        Some(binding) => CString::new(binding)
            .is_ok_and(|binding| unsafe { mw_register_tabs_hotkey(binding.as_ptr()) }),
        None => unsafe { mw_register_tabs_hotkey(std::ptr::null()) },
    }
}

pub fn focus_tabs() {
    unsafe { mw_focus_tabs() };
}

pub struct PaneFocus {
    observer: *mut c_void,
    receiver: Receiver<u32>,
}

impl PaneFocus {
    pub fn listen() -> io::Result<Self> {
        let (sender, receiver) = async_channel::unbounded();
        let callback = RcBlock::new(move |pid: libc::pid_t| {
            if pid > 0 {
                let _ = sender.try_send(pid as u32);
            }
        });
        let observer = unsafe { mw_observe_pane_focus(&callback) };
        if observer.is_null() {
            return Err(io::Error::other("Couldn’t observe native pane focus"));
        }
        Ok(Self { observer, receiver })
    }

    pub async fn receive(&self) -> Option<u32> {
        self.receiver.recv().await.ok()
    }
}

impl Drop for PaneFocus {
    fn drop(&mut self) {
        unsafe { mw_stop_observing_pane_focus(self.observer) };
    }
}

pub struct TabTarget {
    pub window_id: u32,
    pub top_inset: f64,
    pub width: u32,
    pub height: u32,
    pub selection_path: PathBuf,
}

pub struct TabSelection {
    directory: TempDir,
    path: PathBuf,
    revision: u64,
    selected_pid: u32,
    visible: Vec<u32>,
    mode: PaneSelectionMode,
    restore_deadline: Option<Instant>,
}

pub(crate) struct GamePreview {
    path: PathBuf,
    notification: CString,
    next_refresh: Instant,
    modified: Option<SystemTime>,
    image: Option<(u64, Arc<RenderImage>)>,
    decoding: Option<Arc<Image>>,
}

impl GamePreview {
    pub(crate) fn image(&mut self, window: &mut Window, cx: &mut App) -> Option<ImageSource> {
        let now = Instant::now();
        if now >= self.next_refresh {
            self.next_refresh = now + Duration::from_millis(180);
            unsafe { notify_post(self.notification.as_ptr()) };
            if self.decoding.is_none() {
                self.refresh();
            }
        }
        if let Some(source) = &self.decoding
            && let Some(decoded) = source.clone().use_render_image(window, cx)
        {
            if let Some((_, previous)) = self.image.replace((source.id(), decoded)) {
                cx.drop_image(previous, Some(window));
            }
            ImageSource::Image(source.clone()).remove_asset(cx);
            self.decoding = None;
        }
        self.image
            .as_ref()
            .map(|(_, frame)| ImageSource::Render(frame.clone()))
    }

    pub(crate) fn release(self, cx: &mut App) {
        if let Some((_, frame)) = self.image {
            cx.drop_image(frame, None);
        }
        if let Some(source) = self.decoding {
            ImageSource::Image(source).remove_asset(cx);
        }
    }

    fn refresh(&mut self) -> Option<()> {
        let file = fs::File::open(&self.path).ok()?;
        let modified = file.metadata().ok()?.modified().ok()?;
        if self.modified != Some(modified) {
            let mut bytes = Vec::new();
            file.take(1024 * 1024).read_to_end(&mut bytes).ok()?;
            let format = thumbnail_format(&bytes)?;
            let image = Arc::new(Image::from_bytes(format, bytes));
            if self
                .image
                .as_ref()
                .is_none_or(|(current, _)| *current != image.id())
            {
                self.decoding = Some(image);
            }
            self.modified = Some(modified);
        }
        Some(())
    }
}

fn thumbnail_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.ends_with(b"IEND\xae\x42\x60\x82") {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xff, 0xd8]) && bytes.ends_with(&[0xff, 0xd9]) {
        Some(ImageFormat::Jpeg)
    } else {
        None
    }
}

#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
enum PaneSelectionMode {
    FocusGame = 0,
    BehindPalette = 1,
    FocusTabBar = 2,
}

impl TabSelection {
    pub fn new() -> io::Result<Self> {
        let directory = tempfile::Builder::new()
            .prefix("minecraft-tabs-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()?;
        let path = directory.path().join("selection");
        let mut selection = Self {
            directory,
            path,
            revision: 0,
            selected_pid: 0,
            visible: Vec::new(),
            mode: PaneSelectionMode::FocusTabBar,
            restore_deadline: None,
        };
        selection.select_layout(None, &[], false, true)?;
        Ok(selection)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn publish_keybindings(&self, config: &str) -> io::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(self.directory.path())?;
        file.write_all(config.as_bytes())?;
        file.persist(self.path.with_extension("keybindings"))?;
        unsafe { mw_keybindings_changed() };
        Ok(())
    }

    pub fn has_visible_games(&self) -> bool {
        !self.visible.is_empty()
    }

    pub fn behind_overlay(&self) -> bool {
        self.mode == PaneSelectionMode::BehindPalette
    }

    pub fn pending_game_focus(&self) -> bool {
        self.mode == PaneSelectionMode::FocusGame
            && self.selected_pid != 0
            && !self.presentation_confirmed(self.selected_pid)
    }

    fn presentation_confirmed(&self, pid: u32) -> bool {
        fs::read_to_string(self.path.with_extension(format!("presented-{pid}")))
            .ok()
            .and_then(|report| report.split_whitespace().next()?.parse::<u64>().ok())
            == Some(self.revision)
    }

    pub fn awaiting_front(&self, pid: u32) -> bool {
        self.restore_deadline
            .is_some_and(|end| Instant::now() < end)
            && self.visible.contains(&pid)
            && !self.presentation_confirmed(pid)
    }

    pub fn has_presented_pane(&self, pid: u32) -> bool {
        self.visible.contains(&pid)
            && (self.presentation_confirmed(pid)
                || unsafe { mw_game_pane_is_visible(pid as libc::pid_t) })
    }

    pub fn forget_game(&self, pid: u32) {
        for suffix in ["live", "resumed", "presented", "thumbnail"] {
            let _ = fs::remove_file(self.path.with_extension(format!("{suffix}-{pid}")));
        }
    }

    pub(crate) fn game_preview(&self, pid: u32) -> GamePreview {
        let notification = CString::new(format!(
            "com.minecraft-workspace.thumbnail.{}.{pid}",
            std::process::id()
        ))
        .expect("notification name has no NUL bytes");
        GamePreview {
            path: self.path.with_extension(format!("thumbnail-{pid}")),
            notification,
            next_refresh: Instant::now(),
            modified: None,
            image: None,
            decoding: None,
        }
    }

    pub fn select_layout(
        &mut self,
        focused: Option<u32>,
        panes: &[(u32, [f32; 4])],
        behind_palette: bool,
        activate: bool,
    ) -> io::Result<()> {
        let pid = focused
            .filter(|pid| panes.iter().any(|pane| pane.0 == *pid))
            .unwrap_or(0);
        let revision = self.revision.wrapping_add(1);
        let next = self.directory.path().join("next");
        let mode = if panes.is_empty() || (activate && !behind_palette) {
            PaneSelectionMode::FocusGame
        } else if behind_palette {
            PaneSelectionMode::BehindPalette
        } else {
            PaneSelectionMode::FocusTabBar
        };
        let mut data = format!("{pid} {revision} {} {}", self.selected_pid, mode as u8);
        if !panes.is_empty() && panes != [(pid, [0., 0., 1., 1.])] {
            use std::fmt::Write as _;
            let _ = write!(data, " {}", panes.len());
            for &(pane_pid, [x, y, width, height]) in panes {
                let _ = write!(data, "\n{pane_pid} {x} {y} {width} {height}");
            }
        }
        data.push('\n');
        fs::write(&next, data)?;
        fs::rename(next, &self.path)?;
        self.revision = revision;
        self.selected_pid = pid;
        self.visible = panes.iter().map(|pane| pane.0).collect();
        let behind_overlay = mode == PaneSelectionMode::BehindPalette;
        if behind_overlay || panes.is_empty() {
            self.restore_deadline = None;
        } else if self.behind_overlay() {
            self.restore_deadline = Some(Instant::now() + Duration::from_millis(350));
        }
        self.mode = mode;
        unsafe { mw_selection_changed(behind_overlay) };
        Ok(())
    }
}

pub fn language_name(code: &str) -> String {
    unsafe extern "C" {
        fn mw_language_name(code: *const std::ffi::c_char) -> *mut std::ffi::c_char;
    }
    let Ok(value) = CString::new(code) else {
        return code.to_owned();
    };
    unsafe {
        let pointer = mw_language_name(value.as_ptr());
        if pointer.is_null() {
            return code.to_owned();
        }
        let name = std::ffi::CStr::from_ptr(pointer)
            .to_string_lossy()
            .into_owned();
        libc::free(pointer.cast());
        name
    }
}
