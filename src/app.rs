use crate::{
    input::{Job, Outcome, Target},
    native::{self, ClipboardCache, Dialog, wide},
    store::{self, History, Paths, Settings, Status},
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    io,
    ptr::{null, null_mut},
    sync::{Arc, mpsc},
    time::Instant,
};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::{CreateFontIndirectW, DeleteObject, GetObjectW, HFONT, LOGFONTW},
    System::{
        DataExchange::*,
        LibraryLoader::GetModuleHandleW,
        Threading::{GetCurrentThreadId, INFINITE},
    },
    UI::{
        Controls::{EM_SETCUEBANNER, EM_SETLIMITTEXT},
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::*,
    },
};
mod id {
    include!(concat!(env!("OUT_DIR"), "/ids.rs"));
}
use id::*;

const HOT_ID: i32 = 0x5401;
const WAKE: u32 = WM_APP + 1;
const SHORTCUTS: [i32; 3] = [EMERGENCY_KEY, TYPE_KEY, STOP_KEY];
const PANEL: [i32; 12] = [
    PANEL_LINE,
    SEARCH,
    ITEMS,
    LOAD,
    AGAIN,
    COPY,
    PIN,
    DELETE_ITEM,
    PAUSE_HISTORY,
    CLEAR,
    CLEAR_ALL,
    DETAILS,
];

enum Event {
    Command(i32, u32),
    Clipboard(bool),
    Activate(Option<Target>),
    Deactivate,
    Hot(usize),
    HistoryMenu(isize),
    Close,
}
thread_local! { static EVENTS: RefCell<VecDeque<Event>> = const {RefCell::new(VecDeque::new())}; }

// Synchronous Win32 callbacks only enqueue values. Dispatching a nested notification
// while updating controls never borrows the application's mutable state twice.
unsafe extern "system" fn dialog_proc(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    let e = match msg {
        WM_INITDIALOG => return 1,
        WM_ACTIVATE if (w & 0xffff) != WA_INACTIVE as usize => {
            Event::Activate(Target::external(l as HWND))
        }
        WM_ACTIVATE => Event::Deactivate,
        WM_CLIPBOARDUPDATE => Event::Clipboard(true),
        WM_TIMER if w == 1 => Event::Clipboard(false),
        WM_HOTKEY
            if (HOT_ID..HOT_ID + 3).contains(&(w as i32))
                && unsafe { IsWindowEnabled(hwnd) } != 0 =>
        {
            Event::Hot(w - HOT_ID as usize)
        }
        WM_COMMAND => Event::Command((w & 0xffff) as i32, (w >> 16) as u32),
        WM_CONTEXTMENU if w as HWND == unsafe { GetDlgItem(hwnd, ITEMS) } => Event::HistoryMenu(l),
        WM_CLOSE => Event::Close,
        _ => return 0,
    };
    EVENTS.with_borrow_mut(|queue| queue.push_back(e));
    if msg == WM_ACTIVATE { 0 } else { 1 }
}

pub struct App {
    ui: Dialog,
    bold: HFONT,
    paths: Paths,
    settings: Settings,
    history: History,
    cache: ClipboardCache,
    target: Option<Target>,
    job: Option<Job>,
    recording: Option<Uuid>,
    waiting_start: bool,
    visible: bool,
    paused: bool,
    displayed: Vec<Uuid>,
    capture: Option<usize>,
    registered: [bool; 3],
    settings_error: Option<String>,
    history_error: Option<String>,
    writing: Option<mpsc::Receiver<io::Result<()>>>,
    dirty: bool,
    closed: bool,
}

impl App {
    pub fn open(paths: Paths) -> io::Result<Self> {
        let settings = store::load_settings(&paths.settings)?;
        let history = store::load_history(&paths.history, settings.maximum_history_items)?;
        let target = Target::foreground();
        let hwnd = unsafe {
            CreateDialogParamW(
                GetModuleHandleW(null()),
                MAIN_DIALOG as usize as *const u16,
                null_mut(),
                Some(dialog_proc),
                0,
            )
        };
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        let ui = Dialog(hwnd);
        // The primary action uses a semibold version of the dialog font.
        let bold = unsafe {
            let mut font = LOGFONTW::default();
            GetObjectW(
                ui.message(TYPE_TEXT, WM_GETFONT, 0, 0) as _,
                size_of::<LOGFONTW>() as i32,
                (&raw mut font).cast(),
            );
            font.lfWeight = 600;
            CreateFontIndirectW(&font)
        };
        ui.message(TYPE_TEXT, WM_SETFONT, bold as usize, 0);
        let mut app = Self {
            ui,
            bold,
            paths,
            settings,
            history,
            target,
            cache: Default::default(),
            job: None,
            recording: None,
            waiting_start: false,
            visible: false,
            paused: false,
            displayed: vec![],
            capture: None,
            registered: [false; 3],
            settings_error: None,
            history_error: None,
            writing: None,
            dirty: false,
            closed: false,
        };
        ui.message(PREVIEW, EM_SETLIMITTEXT, i32::MAX as usize - 1, 0);
        ui.message(
            SEARCH,
            EM_SETCUEBANNER,
            1,
            wide("Search history...").as_ptr() as isize,
        );
        ui.set(START_DELAY, "500");
        ui.set(KEY_DELAY, "10");
        ui.set(LIMIT, &app.settings.maximum_history_items.to_string());
        ui.check(APPEND_ENTER, true);
        ui.check(TOPMOST, app.settings.always_on_top);
        ui.check(REMOTE, app.settings.remote_compatibility);
        ui.check(SAVE_HISTORY, app.settings.save_type_history);
        ui.check(EMERGENCY_ENABLED, app.settings.emergency_shortcut_enabled);
        ui.enable(STOP, false);
        app.set_topmost();
        app.panel(false);
        for i in 0..3 {
            app.register(i);
        }
        app.key_labels();
        unsafe {
            AddClipboardFormatListener(hwnd);
            SetTimer(hwnd, 1, 500, None);
        }
        app.clipboard(true);
        Ok(app)
    }

    fn status(&self, message: &str) {
        let mut parts = Vec::new();
        for (i, key) in self.settings.keys().into_iter().enumerate() {
            if self.settings.enabled()[i] && !self.registered[i] && self.capture != Some(i) {
                parts.push(format!("{} unavailable", native::key_name(key)));
            }
        }
        if let Some(e) = &self.settings_error {
            parts.push(format!("Settings save failed: {e}"));
        }
        if let Some(e) = &self.history_error {
            parts.push(format!("History save failed: {e}"));
        }
        parts.push(message.to_owned());
        self.ui.set(STATUS, &parts.join(" | "));
    }
    fn set_topmost(&self) {
        unsafe {
            SetWindowPos(
                self.ui.0,
                if self.settings.always_on_top {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
    fn save_settings(&mut self) {
        self.settings_error = store::save(&self.paths.settings, &self.settings)
            .err()
            .map(|e| e.to_string());
        self.status("Settings updated");
    }
    fn unregister(&mut self, i: usize) {
        unsafe {
            UnregisterHotKey(self.ui.0, HOT_ID + i as i32);
        }
        self.registered[i] = false;
    }
    fn register(&mut self, i: usize) {
        self.unregister(i);
        self.registered[i] = self.settings.enabled()[i]
            && native::register(self.ui.0, HOT_ID + i as i32, self.settings.keys()[i]).is_ok();
    }
    fn key_labels(&self) {
        for (i, (id, label)) in SHORTCUTS
            .into_iter()
            .zip(["Emergency", "Type", "Stop"])
            .enumerate()
        {
            let key = if self.capture == Some(i) {
                "Press keys...".into()
            } else if i != 0 && !self.settings.enabled()[i] {
                "Disabled".into()
            } else {
                native::key_name(self.settings.keys()[i])
            };
            self.ui.set(id, &format!("{label}: {key}"));
        }
    }
    fn cancel_capture(&mut self) {
        if let Some(i) = self.capture.take() {
            self.register(i);
            self.key_labels();
            self.status("Shortcut change cancelled");
        }
    }
    fn capture_key(&mut self, code: u32) {
        self.try_capture(code, native::register);
    }
    fn try_capture(&mut self, code: u32, register: impl FnOnce(HWND, i32, u32) -> io::Result<()>) {
        let Some(i) = self.capture else { return };
        if code == u32::from(VK_ESCAPE) {
            self.cancel_capture();
            return;
        }
        if !store::valid_key(code) {
            self.status("Use F1-F24, Pause, or a Ctrl/Alt combination");
            return;
        }
        if self
            .settings
            .keys()
            .iter()
            .enumerate()
            .any(|(j, k)| j != i && self.settings.enabled()[j] && *k == code)
        {
            self.status("Shortcut unavailable; choose another");
            return;
        }
        if let Err(e) = register(self.ui.0, HOT_ID + i as i32, code) {
            self.status(&format!("Windows could not register the shortcut: {e}"));
            return;
        }
        self.settings.set_key(i, code);
        if i != 0 {
            self.settings.set_enabled(i, true);
        }
        if self.settings.enabled()[i] {
            self.registered[i] = true;
        } else {
            self.unregister(i);
        }
        self.capture = None;
        self.key_labels();
        self.save_settings();
    }
    fn clipboard(&mut self, force: bool) {
        if self.job.is_some() {
            return;
        }
        let hwnd = self.ui.0;
        match self
            .cache
            .refresh(unsafe { GetClipboardSequenceNumber() }, force, || {
                native::clipboard_text(hwnd)
            }) {
            Ok(Some(text)) => {
                self.ui.set(PREVIEW, text);
                let status = if text.is_empty() {
                    "Clipboard has no text".into()
                } else {
                    format!("Loaded {} characters", text.encode_utf16().count())
                };
                self.status(&status);
            }
            Err(e) if force => self.status(&format!("Clipboard unavailable: {e}")),
            _ => (),
        }
    }
    fn panel(&mut self, show: bool) {
        self.visible = show;
        unsafe {
            let mut panel = RECT {
                right: if show { 558 } else { 330 },
                ..Default::default()
            };
            let mut outer = RECT::default();
            let mut client = RECT::default();
            MapDialogRect(self.ui.0, &mut panel);
            GetWindowRect(self.ui.0, &mut outer);
            GetClientRect(self.ui.0, &mut client);
            SetWindowPos(
                self.ui.0,
                null_mut(),
                0,
                0,
                panel.right + outer.right - outer.left - client.right,
                outer.bottom - outer.top,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            for id in PANEL {
                ShowWindow(self.ui.child(id), if show { SW_SHOW } else { SW_HIDE });
            }
        }
        if show {
            self.refresh_list();
            self.ui.focus(SEARCH);
        } else {
            self.ui.message(ITEMS, LB_RESETCONTENT, 0, 0);
            self.displayed.clear();
            self.ui.focus(PREVIEW);
        }
    }
    fn selected(&self) -> Option<Uuid> {
        let row = self.ui.message(ITEMS, LB_GETCURSEL, 0, 0);
        usize::try_from(row)
            .ok()
            .and_then(|n| self.displayed.get(n).copied())
    }
    fn refresh_list(&mut self) {
        if !self.visible {
            return;
        }
        let selected = self.selected();
        let query = self.ui.text(SEARCH).to_lowercase();
        self.ui.message(ITEMS, WM_SETREDRAW, 0, 0);
        self.ui.message(ITEMS, LB_RESETCONTENT, 0, 0);
        self.displayed.clear();
        for pinned in [true, false] {
            for item in &self.history.0 {
                if item.is_pinned != pinned
                    || (!query.is_empty() && !item.content.to_lowercase().contains(&query))
                {
                    continue;
                }
                let mut preview = String::new();
                if pinned {
                    preview.push_str("★ ");
                }
                let mut chars = item.content.chars().take_while(|&c| c != '\r' && c != '\n');
                preview.extend(chars.by_ref().take(120));
                if chars.next().is_some() || item.content.contains(['\r', '\n']) {
                    preview.push('…');
                }
                let row = self
                    .ui
                    .message(ITEMS, LB_ADDSTRING, 0, wide(&preview).as_ptr() as isize);
                if row < 0 {
                    continue;
                }
                self.displayed.push(item.id);
                if Some(item.id) == selected {
                    self.ui.message(ITEMS, LB_SETCURSEL, row as usize, 0);
                }
            }
        }
        self.ui.message(ITEMS, WM_SETREDRAW, 1, 0);
        unsafe {
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(self.ui.child(ITEMS), null(), 1);
        }
        self.details();
    }
    fn selected_item(&self) -> Option<&store::Item> {
        let id = self.selected()?;
        self.history.0.iter().find(|i| i.id == id)
    }
    fn details(&self) {
        let item = self.selected_item();
        self.ui.set(
            DETAILS,
            &item
                .map(|i| {
                    format!(
                        "{:?} · used {}× · {}",
                        i.status,
                        i.use_count,
                        i.last_used_at
                            .with_timezone(&chrono::Local)
                            .format("%Y-%m-%d %H:%M")
                    )
                })
                .unwrap_or_default(),
        );
        self.ui.set(
            PIN,
            if item.is_some_and(|i| i.is_pinned) {
                "Unpin"
            } else {
                "Pin"
            },
        );
    }

    // While a write is active, coalesce changes in memory. Only the next writer
    // takes a snapshot; unchanged (possibly large) text is shared through Arc.
    fn save_history(&mut self) {
        self.refresh_list();
        if self.writing.is_some() {
            self.dirty = true;
            return;
        }
        self.dirty = false;
        let items = self.history.0.clone();
        let path = self.paths.history.clone();
        let thread = unsafe { GetCurrentThreadId() };
        let (tx, rx) = mpsc::channel();
        self.writing = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(store::save(&path, &items));
            unsafe {
                PostThreadMessageW(thread, WAKE, 0, 0);
            }
        });
    }
    fn poll_write(&mut self) {
        let Some(rx) = &self.writing else { return };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err(io::Error::other("History writer stopped")),
        };
        self.writing = None;
        self.history_error = result.err().map(|e| e.to_string());
        if self.dirty {
            self.save_history();
        } else {
            self.waiting_start = false;
        }
        if self.history_error.is_some() {
            self.status("Close to retry saving");
        }
    }
    fn close(&mut self) {
        self.stop();
        if let Some(rx) = self.writing.take() {
            self.history_error = rx
                .recv()
                .unwrap_or_else(|_| Err(io::Error::other("History writer stopped")))
                .err()
                .map(|e| e.to_string());
        }
        if self.dirty || self.history_error.is_some() {
            self.history_error = store::save(&self.paths.history, &self.history.0)
                .err()
                .map(|e| e.to_string());
            self.dirty = false;
        }
        if self.settings_error.is_some() {
            self.save_settings();
        }
        if self.history_error.is_some() || self.settings_error.is_some() {
            self.status("Close postponed. Resolve the storage error and retry.");
        } else {
            self.closed = true;
        }
    }
    fn typing_controls(&self, active: bool) {
        for id in [
            TYPE_TEXT,
            REFRESH,
            REMOTE,
            EMERGENCY_ENABLED,
            EMERGENCY_KEY,
            TYPE_KEY,
            STOP_KEY,
        ] {
            self.ui.enable(id, !active);
        }
        self.ui.enable(STOP, active);
    }
    fn start(&mut self, text: Arc<str>, shortcut: u32) -> Result<(), String> {
        if self.job.is_some() {
            return Ok(());
        }
        let target = if shortcut == 0 {
            self.target
        } else {
            Target::foreground().or(self.target)
        }
        .ok_or("Select a field in an external window first")?;
        let job = Job::new(
            target,
            text.clone(),
            shortcut,
            self.ui.num(START_DELAY, 60000)?,
            self.ui.num(KEY_DELAY, 10000)?,
            self.ui.checked(APPEND_ENTER),
            self.settings.remote_compatibility,
        )?;
        if self.settings.save_type_history && !self.paused {
            self.recording = Some(
                self.history
                    .start(text, self.settings.maximum_history_items),
            );
            self.save_history();
            self.waiting_start = true;
        }
        self.job = Some(job);
        self.typing_controls(true);
        self.status("Typing...");
        Ok(())
    }
    fn finish(&mut self, Outcome(status, message): Outcome) {
        self.job = None;
        self.waiting_start = false;
        if let Some(id) = self.recording.take()
            && let Some(item) = self.history.0.iter_mut().find(|i| i.id == id)
        {
            item.status = status;
            self.save_history();
        }
        self.typing_controls(false);
        self.status(&message);
    }
    fn stop(&mut self) {
        if self.job.is_some() {
            self.finish(Outcome(Status::Stopped, "Stopped".into()));
        }
    }
    fn history_action(&mut self, id: i32) -> Result<(), String> {
        if id == PAUSE_HISTORY {
            self.paused = !self.paused;
            self.ui.set(
                id,
                if self.paused {
                    "Resume history"
                } else {
                    "Pause history"
                },
            );
            return Ok(());
        }
        if id == CLEAR || id == CLEAR_ALL {
            let all = id == CLEAR_ALL;
            if self.ui.confirm(if all {
                "Permanently delete ALL history, including pinned entries?"
            } else {
                "Clear unpinned history?"
            }) {
                self.history.0.retain(|i| !all && i.is_pinned);
                self.save_history();
            }
            return Ok(());
        }
        let Some(index) = self
            .selected()
            .and_then(|id| self.history.0.iter().position(|i| i.id == id))
        else {
            return Ok(());
        };
        let item = &self.history.0[index];
        match id {
            LOAD => {
                self.ui.set(PREVIEW, &item.content);
                self.ui.focus(PREVIEW);
            }
            AGAIN => {
                let text = item.content.clone();
                self.ui.set(PREVIEW, &text);
                self.start(text, 0)?;
            }
            COPY => {
                native::copy(self.ui.0, &item.content).map_err(|e| e.to_string())?;
                self.status("Copied to clipboard");
            }
            PIN => {
                self.history.0[index].is_pinned = !item.is_pinned;
                self.history.trim(self.settings.maximum_history_items);
                self.save_history();
            }
            DELETE_ITEM if self.ui.confirm("Delete the selected history item?") => {
                self.history.0.remove(index);
                self.save_history();
            }
            _ => (),
        }
        Ok(())
    }
    fn command(&mut self, id: i32, notification: u32) -> Result<(), String> {
        match (id, notification) {
            (SEARCH, EN_CHANGE) => self.refresh_list(),
            (ITEMS, LBN_SELCHANGE) => {
                self.details();
                if let Some(item) = self.selected_item() {
                    self.ui.set(PREVIEW, &item.content);
                }
            }
            (ITEMS, LBN_DBLCLK) => self.history_action(AGAIN)?,
            (LIMIT, EN_KILLFOCUS) => {
                let limit = self
                    .ui
                    .text(LIMIT)
                    .parse::<i32>()
                    .unwrap_or(self.settings.maximum_history_items)
                    .clamp(20, 1000);
                self.ui.set(LIMIT, &limit.to_string());
                if self.settings.maximum_history_items != limit {
                    self.settings.maximum_history_items = limit;
                    self.history.trim(limit);
                    self.save_settings();
                    self.save_history();
                }
            }
            (_, BN_CLICKED) => match id {
                REFRESH => self.clipboard(true),
                TYPE_TEXT => self.start(self.ui.text(PREVIEW).into(), 0)?,
                STOP => self.stop(),
                HISTORY => self.panel(!self.visible),
                EMERGENCY_KEY | TYPE_KEY | STOP_KEY => {
                    let index = SHORTCUTS.iter().position(|&b| b == id).unwrap();
                    let previous = self.capture;
                    self.cancel_capture();
                    if previous != Some(index) {
                        self.capture = Some(index);
                        self.unregister(index);
                        self.key_labels();
                        self.status("Press the new shortcut, or Escape to cancel");
                    }
                }
                TOPMOST | REMOTE | SAVE_HISTORY | EMERGENCY_ENABLED => {
                    match id {
                        TOPMOST => {
                            self.settings.always_on_top = self.ui.checked(id);
                            self.set_topmost();
                        }
                        REMOTE => self.settings.remote_compatibility = self.ui.checked(id),
                        SAVE_HISTORY => self.settings.save_type_history = self.ui.checked(id),
                        _ => {
                            self.settings.emergency_shortcut_enabled = self.ui.checked(id);
                            self.register(0);
                            if self.settings.emergency_shortcut_enabled && !self.registered[0] {
                                self.settings.emergency_shortcut_enabled = false;
                                self.ui.check(id, false);
                                return Err("Emergency key unavailable".into());
                            }
                        }
                    }
                    self.save_settings();
                }
                LOAD | AGAIN | COPY | PIN | DELETE_ITEM | PAUSE_HISTORY | CLEAR | CLEAR_ALL => {
                    self.history_action(id)?
                }
                IDCANCEL if self.visible => self.panel(false),
                _ => (),
            },
            _ => (),
        }
        Ok(())
    }
    fn remember(&mut self, target: Option<Target>) {
        if let Some(new) = target {
            if let Some(previous) = &mut self.target {
                previous.remember(new);
            } else {
                self.target = Some(new);
            }
        }
    }
    fn menu(&mut self, position: isize) {
        use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
        if !self.visible {
            return;
        }
        let mut p = POINT {
            x: position as i16 as i32,
            y: (position >> 16) as i16 as i32,
        };
        unsafe {
            if position == -1 {
                let row = self.ui.message(ITEMS, LB_GETCURSEL, 0, 0);
                if row < 0 {
                    return;
                }
                let mut rect = RECT::default();
                self.ui.message(
                    ITEMS,
                    LB_GETITEMRECT,
                    row as usize,
                    &mut rect as *mut _ as isize,
                );
                p = POINT {
                    x: rect.left,
                    y: rect.bottom,
                };
                ClientToScreen(self.ui.child(ITEMS), &mut p);
            } else {
                let mut local = p;
                ScreenToClient(self.ui.child(ITEMS), &mut local);
                let hit = self.ui.message(
                    ITEMS,
                    LB_ITEMFROMPOINT,
                    0,
                    (local.y << 16 | (local.x & 0xffff)) as isize,
                );
                if hit >> 16 != 0 || (hit as usize) >= self.displayed.len() {
                    return;
                }
                self.ui.message(ITEMS, LB_SETCURSEL, hit as usize, 0);
                self.details();
            }
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            for (id, label) in [
                (LOAD, "Load to textbox"),
                (AGAIN, "Type again"),
                (COPY, "Copy to clipboard"),
                (PIN, "Pin / Unpin"),
                (DELETE_ITEM, "Delete"),
            ] {
                AppendMenuW(menu, MF_STRING, id as usize, wide(label).as_ptr());
            }
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                self.ui.0,
                null(),
            );
            DestroyMenu(menu);
            if id != 0
                && let Err(e) = self.history_action(id)
            {
                self.status(&e);
            }
        }
    }
    fn event(&mut self, e: Event) {
        match e {
            Event::Close => self.close(),
            Event::HistoryMenu(position) => self.menu(position),
            Event::Activate(target) => {
                self.remember(target);
                if self.job.is_some() {
                    self.stop();
                } else {
                    self.clipboard(false);
                }
            }
            Event::Deactivate => {
                self.cancel_capture();
                self.remember(Target::foreground());
            }
            Event::Clipboard(changed) => {
                if changed {
                    self.cache.invalidate();
                }
                self.clipboard(false);
            }
            Event::Hot(i) if self.capture.is_some() => self.capture_key(self.settings.keys()[i]),
            Event::Hot(1) => {
                if let Err(e) = self.start(
                    self.ui.text(PREVIEW).into(),
                    self.settings.type_shortcut_key_data,
                ) {
                    self.status(&e);
                }
            }
            Event::Hot(_) => self.stop(),
            Event::Command(id, n) => {
                if let Err(e) = self.command(id, n) {
                    self.status(&e);
                }
            }
        }
    }
    fn key(&mut self, msg: &MSG) -> bool {
        if msg.message != WM_KEYDOWN && msg.message != WM_SYSKEYDOWN {
            return false;
        }
        let vk = msg.wParam as u16;
        let mods = (unsafe { GetKeyState(VK_SHIFT.into()) } < 0) as u32
            | (((unsafe { GetKeyState(VK_CONTROL.into()) } < 0) as u32) << 1)
            | (((unsafe { GetKeyState(VK_MENU.into()) } < 0) as u32) << 2);
        let code = mods << 16 | u32::from(vk);
        if self.capture.is_some() {
            self.capture_key(code);
            return true;
        }
        if code == 0x20048 {
            self.panel(true);
            return true;
        }
        for (i, key) in self.settings.keys().into_iter().enumerate() {
            if code == key && self.settings.enabled()[i] && !self.registered[i] {
                self.event(Event::Hot(i));
                return true;
            }
        }
        if vk == VK_ESCAPE && self.visible {
            self.panel(false);
            return true;
        }
        if self.visible && msg.hwnd == self.ui.child(ITEMS) {
            let id = match (vk, mods) {
                (VK_RETURN, 2) => AGAIN,
                (VK_RETURN, 0) => LOAD,
                (VK_DELETE, 0) => DELETE_ITEM,
                _ => return false,
            };
            if let Err(e) = self.history_action(id) {
                self.status(&e);
            }
            return true;
        }
        false
    }

    pub fn run(&mut self) -> io::Result<()> {
        unsafe {
            ShowWindow(self.ui.0, SW_SHOW);
        }
        while !self.closed {
            // Drain native input before every character, including at zero delay.
            let mut msg = MSG::default();
            for _ in 0..64 {
                if unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } == 0 {
                    break;
                }
                if msg.message == WM_QUIT {
                    self.close();
                    break;
                }
                if !self.key(&msg) && unsafe { IsDialogMessageW(self.ui.0, &msg) } == 0 {
                    unsafe {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                self.drain();
                if self.closed {
                    break;
                }
            }
            self.drain();
            if self.closed {
                break;
            }
            self.poll_write();
            if !self.waiting_start
                && let Some(job) = &mut self.job
                && Instant::now() >= job.due
                && let Some(result) = job.tick()
            {
                self.finish(result);
            }
            let wait = if self.waiting_start {
                INFINITE
            } else {
                self.job.as_ref().map_or(INFINITE, |j| {
                    let delta = j.due.saturating_duration_since(Instant::now());
                    delta.as_nanos().div_ceil(1_000_000) as u32
                })
            };
            if unsafe {
                MsgWaitForMultipleObjectsEx(0, null(), wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
            } == WAIT_FAILED
            {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
    fn drain(&mut self) {
        while !self.closed
            && let Some(e) = EVENTS.with_borrow_mut(VecDeque::pop_front)
        {
            self.event(e);
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            for i in 0..3 {
                UnregisterHotKey(self.ui.0, HOT_ID + i);
            }
            RemoveClipboardFormatListener(self.ui.0);
            KillTimer(self.ui.0, 1);
            DestroyWindow(self.ui.0);
            DeleteObject(self.bold);
        }
        EVENTS.with_borrow_mut(VecDeque::clear);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::Temp;

    fn open(tmp: &Temp) -> App {
        let paths = tmp.paths();
        let s = Settings {
            emergency_shortcut_enabled: false,
            type_shortcut_enabled: false,
            stop_shortcut_enabled: false,
            ..Default::default()
        };
        store::save(&paths.settings, &s).unwrap();
        App::open(paths).unwrap()
    }
    #[test]
    fn native_dialog_history_commands_and_close_flush() {
        let tmp = Temp::new();
        let mut app = open(&tmp);
        let ui = app.ui;
        assert!(Target::external(ui.0).is_none());
        assert!(Target::external(ui.child(PREVIEW)).is_none());
        assert_eq!(ui.text(START_DELAY), "500");
        assert!(ui.checked(APPEND_ENTER));
        app.history.start("first".into(), 100);
        let second = app.history.start("second".into(), 100);
        app.save_history();
        assert_eq!(ui.message(ITEMS, LB_GETCOUNT, 0, 0), 0);
        // Drive the real dialog procedure and WM_COMMAND routing without injecting desktop input.
        unsafe {
            SendMessageW(
                ui.0,
                WM_COMMAND,
                HISTORY as usize,
                ui.child(HISTORY) as isize,
            );
        }
        app.drain();
        assert!(app.visible);
        assert_eq!(ui.message(ITEMS, LB_GETCOUNT, 0, 0), 2);
        ui.set(SEARCH, "ECON");
        app.drain();
        assert_eq!(ui.message(ITEMS, LB_GETCOUNT, 0, 0), 1);
        ui.message(ITEMS, LB_SETCURSEL, 0, 0);
        app.history_action(LOAD).unwrap();
        assert_eq!(ui.text(PREVIEW), "second");
        app.history_action(PIN).unwrap();
        assert_eq!(app.selected(), Some(second));
        app.close();
        assert!(app.closed);
        let stored = store::load_history(&tmp.paths().history, 100).unwrap();
        assert!(stored.0.iter().find(|i| i.id == second).unwrap().is_pinned);
    }
    #[test]
    fn shortcut_capture_persists_and_conflicts_preserve_the_previous_key() {
        let tmp = Temp::new();
        let mut app = open(&tmp);
        app.command(TYPE_KEY, BN_CLICKED).unwrap();
        app.capture_key(0x20048); // Reserved for history.
        assert_eq!(app.capture, Some(1));
        let key = 0x60087;
        app.try_capture(key, |_, _, _| Err(io::Error::from_raw_os_error(5)));
        assert_eq!(app.capture, Some(1));
        assert!(!app.settings.type_shortcut_enabled);
        app.try_capture(key, |hwnd, id, code| {
            assert!(!hwnd.is_null());
            assert_eq!((id, code), (HOT_ID + 1, key));
            Ok(())
        });
        assert!(app.registered[1]);
        let before = app.settings.stop_shortcut_key_data;
        app.command(STOP_KEY, BN_CLICKED).unwrap();
        app.capture_key(key);
        assert_eq!(app.capture, Some(2));
        app.capture_key(VK_ESCAPE.into());
        assert_eq!(app.settings.stop_shortcut_key_data, before);
        let saved = store::load_settings(&app.paths.settings).unwrap();
        assert!(saved.type_shortcut_enabled && !saved.stop_shortcut_enabled);
        assert_eq!(saved.type_shortcut_key_data, key);
    }
    #[test]
    fn native_close_retries_settings_and_history() {
        let tmp = Temp::new();
        let mut app = open(&tmp);
        let paths = tmp.paths();
        std::fs::remove_file(&paths.settings).unwrap();
        std::fs::create_dir(&paths.settings).unwrap();
        std::fs::create_dir(&paths.history).unwrap();
        app.ui.check(SAVE_HISTORY, true);
        app.command(SAVE_HISTORY, BN_CLICKED).unwrap();
        app.ui.check(SAVE_HISTORY, false);
        app.command(SAVE_HISTORY, BN_CLICKED).unwrap();
        app.history.start("retry".into(), 20);
        app.save_history();
        app.close();
        assert!(!app.closed && !app.settings.save_type_history);
        assert!(app.history_error.is_some() && app.settings_error.is_some());
        std::fs::remove_dir(&paths.settings).unwrap();
        std::fs::remove_dir(&paths.history).unwrap();
        app.close();
        assert!(app.closed);
        assert!(
            !store::load_settings(&paths.settings)
                .unwrap()
                .save_type_history
        );
        assert_eq!(store::load_history(&paths.history, 20).unwrap().0.len(), 1);
    }
}
