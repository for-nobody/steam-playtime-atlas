use super::instance::Owner;
use super::scheduler::request_id;
use super::{Action, Backend, Control, Coverage, Issue, Phase, Snapshot, Wake, Worker};
use crate::collection::local_path::LocalDirectory;
use crate::lifecycle::data_directory;
use crate::storage::schema::locale::{preference, text, windows};
use crate::timing::clock::civil_clock;
use std::cell::Cell;
use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};

type Handle = *mut c_void;
type Window = *mut c_void;
const ICON_MESSAGE: u32 = 0x8001;
const STATE_MESSAGE: u32 = 0x8002;
const ICON_ID: u32 = 1;
const RETRY_TIMER: usize = 1;
const SYNC: usize = 1;
const PAUSE: usize = 2;
const RESUME: usize = 3;
const FOLDER: usize = 4;
const PREFER_TRAY: usize = 5;
const AUTOSTART: usize = 6;
const ABOUT: usize = 7;
const EXIT: usize = 8;
const REPAIR_AUTOSTART: usize = 9;
const VIEW: usize = 10;
const REBUILD: usize = 11;
const PENDING: usize = 12;
const REVIEW: usize = 15;
const LANGUAGE: usize = 20;
const EDIT: usize = 13;
const CLOSE_EDITORS: usize = 14;
const SEPARATOR: u32 = 0x800;
const GRAYED: u32 = 0x1;
const CHECKED: u32 = 0x8;

pub(crate) fn run(parent: &Path, owner: &Owner<'_>, backend: impl Backend) -> Result<(), Issue> {
    let module = unsafe { GetModuleHandleW(null()) };
    let class_name = wide("PlaytimeAtlasResident");
    let class = WindowClass {
        size: size_of::<WindowClass>() as u32,
        style: 0,
        procedure: Some(window_proc),
        class_extra: 0,
        window_extra: 0,
        instance: module,
        icon: null_mut(),
        cursor: null_mut(),
        brush: null_mut(),
        menu: null(),
        name: class_name.as_ptr(),
        small_icon: null_mut(),
    };
    if unsafe { RegisterClassExW(&class) } == 0 {
        return Err(Issue::Startup);
    }
    let _class = Registered {
        module,
        name: class_name,
    };
    let window = unsafe {
        CreateWindowExW(
            0,
            class.name,
            class.name,
            0x8000_0000,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module,
            null_mut(),
        )
    };
    if window.is_null() {
        return Err(Issue::Startup);
    }
    let window = WindowGuard(window);
    let destination = Arc::new(AtomicIsize::new(window.0 as isize));
    let posted = Arc::clone(&destination);
    let control = Control::new(move || {
        let window = posted.load(Ordering::Acquire) as Window;
        if !window.is_null() {
            unsafe { PostMessageW(window, STATE_MESSAGE, 0, 0) };
        }
    });
    let original = Icon::new(module)?;
    let mut ui = Box::new(Ui {
        window: window.0,
        icon: original.0,
        control: control.clone(),
        folder: data_directory(parent),
        language: Cell::new(windows(preference(parent))),
        taskbar_created: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
        added: Cell::new(false),
        menu_open: Cell::new(false),
        icon_attempts: Cell::new(0),
        failed: Cell::new(false),
    });
    if ui.taskbar_created == 0 {
        return Err(Issue::Startup);
    }
    let server = owner.listen(control.clone()).map_err(|_| Issue::Startup)?;
    unsafe { SetWindowLongPtrW(window.0, -21, (&mut *ui as *mut Ui) as isize) };
    ui.install_icon();
    let worker = match Worker::spawn(control, backend) {
        Ok(worker) => worker,
        Err(_) => {
            ui.remove_icon();
            unsafe { SetWindowLongPtrW(window.0, -21, 0) };
            return Err(Issue::Startup);
        }
    };
    let messages = message_loop();
    ui.exit();
    let result = worker.join();
    destination.store(0, Ordering::Release);
    ui.remove_icon();
    unsafe { SetWindowLongPtrW(window.0, -21, 0) };
    drop(window);
    drop(server);
    if ui.failed.get() || messages.is_err() {
        return Err(Issue::Startup);
    }
    result
}

fn message_loop() -> io::Result<()> {
    let mut message = Message::default();
    loop {
        match unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } {
            0 => return Ok(()),
            -1 => return Err(io::Error::last_os_error()),
            _ => unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            },
        }
    }
}

struct Registered {
    module: Handle,
    name: Vec<u16>,
}

impl Drop for Registered {
    fn drop(&mut self) {
        unsafe { UnregisterClassW(self.name.as_ptr(), self.module) };
    }
}

struct WindowGuard(Window);

impl Drop for WindowGuard {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

struct Icon(Handle);

impl Icon {
    fn new(module: Handle) -> Result<Self, Issue> {
        // Original 16px clock, drawn into Win32 AND/XOR masks at startup.
        let mut mask = [0u8; 32];
        let mut colors = [0u32; 256];
        for y in 0..16usize {
            for x in 0..16usize {
                let dx = 2 * x as i32 - 15;
                let dy = 2 * y as i32 - 15;
                let radius = dx * dx + dy * dy;
                if radius > 213 {
                    mask[y * 2 + x / 8] |= 0x80 >> (x % 8);
                    continue;
                }
                colors[y * 16 + x] = if radius > 150
                    || (x == 7 && (6..=11).contains(&y))
                    || (y == 7 && (7..=11).contains(&x))
                {
                    0xffe8_f4ff
                } else {
                    0xff14_4f87
                };
            }
        }
        let icon =
            unsafe { CreateIcon(module, 16, 16, 1, 32, mask.as_ptr(), colors.as_ptr().cast()) };
        if icon.is_null() {
            Err(Issue::Startup)
        } else {
            Ok(Self(icon))
        }
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        unsafe { DestroyIcon(self.0) };
    }
}

struct Ui {
    window: Window,
    icon: Handle,
    control: Control,
    folder: PathBuf,
    language: Cell<usize>,
    taskbar_created: u32,
    added: Cell<bool>,
    menu_open: Cell<bool>,
    icon_attempts: Cell<u8>,
    failed: Cell<bool>,
}

impl Ui {
    fn notify(&self, operation: u32, show: bool, version: u32) -> bool {
        let mut data = NotifyIcon {
            size: size_of::<NotifyIcon>() as u32,
            window: self.window,
            id: ICON_ID,
            flags: if show { 1 | 2 | 4 | 0x80 } else { 0 },
            callback: ICON_MESSAGE,
            icon: self.icon,
            tip: [0; 128],
            state: 0,
            state_mask: 0,
            info: [0; 256],
            version,
            title: [0; 64],
            info_flags: 0,
            guid: [0; 16],
            balloon: null_mut(),
        };
        for (slot, unit) in data
            .tip
            .iter_mut()
            .take(127)
            .zip(status_in(self.control.snapshot(), self.language.get()).encode_utf16())
        {
            *slot = unit;
        }
        unsafe { Shell_NotifyIconW(operation, &mut data) != 0 }
    }

    fn install_icon(&self) {
        if matches!(
            self.control.snapshot().phase,
            Phase::Stopping | Phase::Stopped
        ) {
            return;
        }
        if self.added.get() {
            if self.notify(1, true, 0) {
                return;
            }
            self.remove_icon();
        }
        let attempt = self.icon_attempts.get() + 1;
        self.icon_attempts.set(attempt);
        if self.notify(0, true, 0) {
            self.added.set(true);
            if self.notify(4, false, 4) {
                self.control.set_icon(true);
                self.icon_attempts.set(0);
                unsafe { KillTimer(self.window, RETRY_TIMER) };
                return;
            }
            self.remove_icon();
        }
        if attempt >= 10 || unsafe { SetTimer(self.window, RETRY_TIMER, 1000, null()) } == 0 {
            self.failed.set(true);
            self.exit();
        }
    }

    fn remove_icon(&self) {
        if self.added.replace(false) {
            self.notify(2, false, 0);
        }
        self.control.set_icon(false);
        unsafe { KillTimer(self.window, RETRY_TIMER) };
    }

    fn exit(&self) {
        self.control.submit(u128::MAX, Action::Exit);
    }

    fn system_change(&self) {
        self.control.notices().post(Wake {
            clock: true,
            ..Wake::default()
        });
    }

    fn menu(&self, mut x: i32, mut y: i32) {
        if self.menu_open.replace(true) {
            return;
        }
        if (x, y) == (-1, -1) {
            let mut point = Point::default();
            unsafe { GetCursorPos(&mut point) };
            (x, y) = (point.x, point.y);
        }
        if let Ok(menu) = self.build_menu() {
            unsafe { SetForegroundWindow(self.window) };
            let selected = unsafe { TrackPopupMenu(menu.0, 0x0182, x, y, 0, self.window, null()) };
            unsafe {
                PostMessageW(self.window, 0, 0, 0);
                self.notify(3, false, 0);
            }
            self.menu_open.set(false);
            self.command(selected as usize);
        } else {
            self.menu_open.set(false);
        }
    }

    fn build_menu(&self) -> Result<Menu, Issue> {
        let snapshot = self.control.snapshot();
        let pref = self.folder.parent().map_or(0, preference);
        self.language.set(windows(pref));
        let msg = |key| text(self.language.get(), key);
        let menu = Menu::new()?;
        menu.item(GRAYED, 0, status_in(snapshot, self.language.get()))?;
        if let Some(commit) = snapshot.last_complete
            && let Ok(clock) = civil_clock(commit.utc_micros)
        {
            let t = clock.time;
            menu.item(
                GRAYED,
                0,
                &format!(
                    "{}  {:04}-{:02}-{:02} {:02}:{:02} UTC",
                    msg("tray.last"),
                    t.year,
                    t.month,
                    t.day,
                    t.hour,
                    t.minute
                ),
            )?;
        }
        let counts = snapshot.pending.map_or_else(
            || msg("tray.unknown").into(),
            |counts| {
                ["{a}", "{b}", "{c}", "{d}", "{e}"]
                    .into_iter()
                    .zip([
                        counts.open,
                        counts.estimates,
                        counts.unresolved,
                        counts.source_reviews,
                        counts.suggestions,
                    ])
                    .fold(msg("tray.counts").to_owned(), |s, (k, v)| {
                        s.replace(k, &v.to_string())
                    })
            },
        );
        menu.item(GRAYED, 0, &counts)?;
        if let Some(error) = snapshot.report_error {
            menu.item(
                GRAYED,
                0,
                match error {
                    Issue::Browser => msg("tray.browser"),
                    Issue::Busy => msg("tray.busy"),
                    Issue::ReportData => msg("tray.data"),
                    _ => msg("tray.failed"),
                },
            )?;
        }
        let available = if matches!(snapshot.phase, Phase::Ready | Phase::Paused) {
            0
        } else {
            GRAYED
        };
        menu.item(available, VIEW, msg("tray.view"))?;
        menu.item(available, PENDING, msg("tray.pending"))?;
        menu.item(available, REBUILD, msg("tray.rebuild"))?;
        menu.item(available, REVIEW, msg("tray.review"))?;
        menu.item(available, EDIT, msg("tray.edit"))?;
        menu.item(0, CLOSE_EDITORS, msg("tray.close"))?;
        menu.item(SEPARATOR, 0, "")?;
        menu.item(
            if snapshot.phase == Phase::Ready {
                0
            } else {
                GRAYED
            },
            SYNC,
            msg("tray.sync"),
        )?;
        match snapshot.phase {
            Phase::Paused => menu.item(0, RESUME, msg("tray.resume"))?,
            _ => menu.item(
                if snapshot.phase == Phase::Ready {
                    0
                } else {
                    GRAYED
                },
                PAUSE,
                msg("tray.pause"),
            )?,
        }
        menu.item(0, FOLDER, msg("tray.folder"))?;
        let settings = Menu::new()?;
        let prefs = snapshot.settings.unwrap_or_default();
        let item = |on| {
            if snapshot.settings.is_none() {
                GRAYED
            } else if on {
                CHECKED
            } else {
                0
            }
        };
        settings.item(item(prefs.prefer_tray), PREFER_TRAY, msg("tray.resident"))?;
        settings.item(item(prefs.launch_at_login), AUTOSTART, msg("tray.login"))?;
        if prefs.launch_at_login && !prefs.registration_matches {
            settings.item(0, REPAIR_AUTOSTART, msg("tray.repair"))?;
        }
        if prefs.registration_matches && prefs.startup_allowed != Some(true) {
            settings.item(
                GRAYED,
                0,
                if prefs.startup_allowed == Some(false) {
                    msg("tray.disabled")
                } else {
                    msg("tray.unknownLogin")
                },
            )?;
        }
        let languages = Menu::new()?;
        for (i, label) in [
            msg("settings.system"),
            "简体中文",
            "繁體中文",
            "English",
            "日本語",
        ]
        .into_iter()
        .enumerate()
        {
            languages.item(item(i == usize::from(pref)), LANGUAGE + i, label)?;
        }
        settings.submenu(languages, msg("settings.language"))?;
        menu.submenu(settings, msg("tray.settings"))?;
        menu.item(0, ABOUT, msg("tray.about"))?;
        menu.item(SEPARATOR, 0, "")?;
        menu.item(0, EXIT, msg("tray.exit"))?;
        Ok(menu)
    }

    fn command(&self, command: usize) {
        let snapshot = self.control.snapshot();
        let id = request_id().unwrap_or(0);
        let action = match (snapshot.phase, command) {
            (_, EXIT) => {
                self.exit();
                return;
            }
            (Phase::Stopping | Phase::Stopped, _) => return,
            (Phase::Ready | Phase::Paused, n) if (LANGUAGE..LANGUAGE + 5).contains(&n) => {
                Action::Language((n - LANGUAGE) as u8)
            }
            (Phase::Ready, SYNC) => Action::Refresh,
            (Phase::Ready | Phase::Paused, REVIEW) => Action::ReviewHistory,
            (Phase::Ready | Phase::Paused, VIEW | PENDING) => Action::View(command == PENDING),
            (Phase::Ready | Phase::Paused, REBUILD) => Action::Rebuild,
            (Phase::Ready | Phase::Paused, EDIT) => Action::OpenEditor,
            (_, CLOSE_EDITORS) => {
                self.control.end_editing();
                return;
            }
            (Phase::Ready, PAUSE) => Action::Pause,
            (Phase::Paused, RESUME) => Action::Resume,
            (_, PREFER_TRAY) if snapshot.settings.is_some() => {
                Action::PreferTray(!snapshot.settings.unwrap_or_default().prefer_tray)
            }
            (_, AUTOSTART) if snapshot.settings.is_some() => {
                Action::LaunchAtLogin(!snapshot.settings.unwrap_or_default().launch_at_login)
            }
            (_, REPAIR_AUTOSTART)
                if snapshot.settings.is_some_and(|settings| {
                    settings.launch_at_login && !settings.registration_matches
                }) =>
            {
                Action::LaunchAtLogin(true)
            }
            (_, FOLDER) => {
                self.open_folder();
                return;
            }
            (_, ABOUT) => {
                let version = concat!("PlaytimeAtlas ", env!("CARGO_PKG_VERSION"));
                unsafe {
                    MessageBoxW(
                        self.window,
                        wide(version).as_ptr(),
                        wide(text(self.language.get(), "tray.about")).as_ptr(),
                        0x40,
                    )
                };
                return;
            }
            _ => return,
        };
        self.control.submit(id, action);
    }

    fn open_folder(&self) {
        if let Ok(_verified) = LocalDirectory::pin(&self.folder) {
            let path: Vec<u16> = self.folder.as_os_str().encode_wide().chain([0]).collect();
            unsafe {
                ShellExecuteW(
                    self.window,
                    wide("open").as_ptr(),
                    path.as_ptr(),
                    null(),
                    null(),
                    1,
                )
            };
        }
    }
}

pub(crate) fn open_report(parent: &Path, pending: bool) -> Result<(), Issue> {
    crate::report::publish::open_with(parent, pending, open_uri)
}
pub(super) fn open_uri(uri: &str) -> bool {
    // SAFETY: constant verb and a publisher or listener generated URI, no shell arguments.
    unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            wide(uri).as_ptr(),
            null(),
            null(),
            1,
        ) as isize
            > 32
    }
}
pub(crate) fn status_in(snapshot: Snapshot, language: usize) -> &'static str {
    let msg = |key| text(language, key);
    match (
        snapshot.phase,
        snapshot.busy,
        snapshot.coverage,
        snapshot.error,
    ) {
        (Phase::Stopping | Phase::Stopped, ..) => msg("tray.stopping"),
        (Phase::Starting, ..) => msg("tray.starting"),
        (Phase::Pausing, ..) => msg("tray.pausing"),
        (Phase::Paused, ..) => msg("tray.paused"),
        (Phase::Resuming, ..) => msg("tray.resuming"),
        (_, true, ..) => msg("tray.syncing"),
        (_, _, Coverage::Unavailable, _) => msg("tray.noSource"),
        (_, _, _, Some(Issue::Key)) => msg("tray.key"),
        (_, _, _, Some(Issue::Busy)) => msg("tray.dbBusy"),
        (_, _, _, Some(Issue::DiskFull)) => msg("tray.space"),
        (_, _, _, Some(Issue::RecoveryRequired)) => msg("tray.recovery"),
        (_, _, _, Some(_)) => msg("tray.error"),
        (_, _, Coverage::Partial, _) => msg("tray.partial"),
        (_, _, Coverage::Complete, _) if snapshot.listening => msg("tray.healthy"),
        _ => msg("tray.waiting"),
    }
}

unsafe extern "system" fn window_proc(window: Window, message: u32, w: usize, l: isize) -> isize {
    let pointer = unsafe { GetWindowLongPtrW(window, -21) } as *const Ui;
    if pointer.is_null() {
        return unsafe { DefWindowProcW(window, message, w, l) };
    }
    let ui = unsafe { &*pointer };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match message {
        STATE_MESSAGE => {
            if ui.control.snapshot().phase == Phase::Stopped {
                unsafe { PostQuitMessage(0) };
            } else if ui.added.get() {
                ui.install_icon();
            }
            0
        }
        ICON_MESSAGE if ((l as usize >> 16) & 0xffff) == ICON_ID as usize => {
            if matches!(l as u16, 0x007b | 0x0400 | 0x0401) {
                ui.menu(w as i16 as i32, (w >> 16) as i16 as i32);
            }
            0
        }
        0x0113 if w == RETRY_TIMER => {
            ui.install_icon();
            0
        }
        0x0218 if matches!(w, 7 | 18) => {
            ui.system_change();
            1
        }
        0x001a | 0x001e => {
            ui.system_change();
            0
        }
        0x0011 => 1,
        0x0016 if w != 0 => {
            ui.exit();
            0
        }
        0x0010 => {
            ui.exit();
            0
        }
        _ if message == ui.taskbar_created => {
            ui.install_icon();
            0
        }
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }));
    if let Ok(result) = result {
        result
    } else {
        ui.failed.set(true);
        ui.exit();
        0
    }
}

struct Menu(Handle);

impl Menu {
    fn new() -> Result<Self, Issue> {
        let handle = unsafe { CreatePopupMenu() };
        if handle.is_null() {
            Err(Issue::Startup)
        } else {
            Ok(Self(handle))
        }
    }

    fn item(&self, flags: u32, id: usize, text: &str) -> Result<(), Issue> {
        if unsafe { AppendMenuW(self.0, flags, id, wide(text).as_ptr()) } == 0 {
            Err(Issue::Startup)
        } else {
            Ok(())
        }
    }

    fn submenu(&self, child: Menu, label: &str) -> Result<(), Issue> {
        self.item(0x10, child.0 as usize, label)?;
        std::mem::forget(child); // parent menu owns all attached submenus
        Ok(())
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        unsafe { DestroyMenu(self.0) };
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
pub(crate) fn verify_menu(control: Control, count: usize) -> Result<(u32, u32), Issue> {
    static EXCLUSIVE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = EXCLUSIVE.lock().unwrap();
    let ui = Ui {
        window: null_mut(),
        icon: null_mut(),
        control,
        folder: PathBuf::new(),
        language: Cell::new(0),
        taskbar_created: 0,
        added: Cell::new(false),
        menu_open: Cell::new(false),
        icon_attempts: Cell::new(0),
        failed: Cell::new(false),
    };
    let process = unsafe { GetCurrentProcess() };
    drop(ui.build_menu()?);
    let before = unsafe { GetGuiResources(process, 1) };
    for _ in 0..count {
        drop(ui.build_menu()?);
    }
    let after = unsafe { GetGuiResources(process, 1) };
    Ok((before, after))
}

#[cfg(test)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> Handle;
}

#[cfg(test)]
#[link(name = "user32")]
unsafe extern "system" {
    fn GetGuiResources(process: Handle, flags: u32) -> u32;
}

#[cfg(test)]
mod tests {
    #[test]
    fn builds_an_unshown_menu_for_a_starting_worker() {
        let (before, after) = super::verify_menu(super::Control::new(|| {}), 1).unwrap();
        assert_eq!(before, after);
    }
}

#[repr(C)]
struct WindowClass {
    size: u32,
    style: u32,
    procedure: Option<unsafe extern "system" fn(Window, u32, usize, isize) -> isize>,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    brush: Handle,
    menu: *const u16,
    name: *const u16,
    small_icon: Handle,
}

#[repr(C)]
struct NotifyIcon {
    size: u32,
    window: Window,
    id: u32,
    flags: u32,
    callback: u32,
    icon: Handle,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    version: u32,
    title: [u16; 64],
    info_flags: u32,
    guid: [u8; 16],
    balloon: Handle,
}

#[repr(C)]
#[derive(Default)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Default)]
struct Message {
    window: Window,
    message: u32,
    w: usize,
    l: isize,
    time: u32,
    point: Point,
    private: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn Shell_NotifyIconW(message: u32, data: *mut NotifyIcon) -> i32;
    fn ShellExecuteW(
        window: Window,
        operation: *const u16,
        file: *const u16,
        params: *const u16,
        directory: *const u16,
        show: i32,
    ) -> Handle;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(class: *const WindowClass) -> u16;
    fn UnregisterClassW(name: *const u16, module: Handle) -> i32;
    fn CreateWindowExW(
        extra: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Window,
        menu: Handle,
        instance: Handle,
        parameter: *mut c_void,
    ) -> Window;
    fn DestroyWindow(window: Window) -> i32;
    fn SetWindowLongPtrW(window: Window, slot: i32, value: isize) -> isize;
    fn GetWindowLongPtrW(window: Window, slot: i32) -> isize;
    fn DefWindowProcW(window: Window, message: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(message: *mut Message, window: Window, low: u32, high: u32) -> i32;
    fn TranslateMessage(message: *const Message) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn PostMessageW(window: Window, message: u32, w: usize, l: isize) -> i32;
    fn PostQuitMessage(code: i32);
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn SetTimer(window: Window, id: usize, milliseconds: u32, callback: *const ()) -> usize;
    fn KillTimer(window: Window, id: usize) -> i32;
    fn CreateIcon(
        module: Handle,
        width: i32,
        height: i32,
        planes: u8,
        bits: u8,
        and_mask: *const u8,
        xor_mask: *const u8,
    ) -> Handle;
    fn DestroyIcon(icon: Handle) -> i32;
    fn CreatePopupMenu() -> Handle;
    fn DestroyMenu(menu: Handle) -> i32;
    fn AppendMenuW(menu: Handle, flags: u32, id: usize, title: *const u16) -> i32;
    fn TrackPopupMenu(
        menu: Handle,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        owner: Window,
        rect: *const c_void,
    ) -> i32;
    fn SetForegroundWindow(window: Window) -> i32;
    fn GetCursorPos(point: *mut Point) -> i32;
    fn MessageBoxW(window: Window, text: *const u16, title: *const u16, kind: u32) -> i32;
}
