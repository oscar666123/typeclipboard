use crate::store::Status;
use std::{
    io, ptr,
    sync::Arc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub window: HWND,
    pub focus: HWND,
    process: u32,
    thread: u32,
}

impl Target {
    pub fn external(hwnd: HWND) -> Option<Self> {
        unsafe {
            let window = GetAncestor(hwnd, GA_ROOT);
            let mut process = 0;
            let thread = GetWindowThreadProcessId(window, &mut process);
            if thread == 0 || process == std::process::id() {
                return None;
            }
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            let focus = if GetGUIThreadInfo(thread, &mut info) != 0 {
                info.hwndFocus
            } else {
                ptr::null_mut()
            };
            Some(Self {
                window,
                focus,
                process,
                thread,
            })
        }
    }
    pub fn foreground() -> Option<Self> {
        Self::external(unsafe { GetForegroundWindow() })
    }
    // Keep the known field when Windows reports the same window without one.
    pub fn remember(&mut self, new: Self) {
        if !(self.same_window(new) && new.focus.is_null()) {
            *self = new;
        }
    }
    fn same_window(&self, other: Self) -> bool {
        (self.window, self.thread, self.process) == (other.window, other.thread, other.process)
    }
    fn check(&mut self, foreground: Option<Self>) -> Result<(), Outcome> {
        let active = foreground
            .filter(|active| self.same_window(*active))
            .ok_or_else(|| Outcome::stopped("Target window changed"))?;
        if self.focus.is_null() {
            self.focus = active.focus;
        }
        if self.focus != active.focus {
            return Err(Outcome::stopped("Target field changed"));
        }
        Ok(())
    }
}

pub fn down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) < 0 }
}
pub fn caps_lock() -> bool {
    unsafe { GetKeyState(VK_CAPITAL as i32) & 1 != 0 }
}
pub fn held_shortcut(code: u32) -> bool {
    down(code as u16)
        || [(1, VK_SHIFT), (2, VK_CONTROL), (4, VK_MENU)]
            .iter()
            .any(|(mask, vk)| code >> 16 & mask != 0 && down(*vk))
}

const US_KEYS: [Option<(u16, bool)>; 128] = {
    const ROWS: [(u16, &str, &str); 5] = [
        (0x02, "1234567890-=", "!@#$%^&*()_+"),
        (0x10, "qwertyuiop[]", "QWERTYUIOP{}"),
        (0x1e, "asdfghjkl;'\u{60}", "ASDFGHJKL:\"~"),
        (0x2b, "\\", "|"),
        (0x2c, "zxcvbnm,./", "ZXCVBNM<>?"),
    ];
    let mut keys = [None; 128];
    let mut row = 0;
    while row < ROWS.len() {
        let (base, plain, shifted) = ROWS[row];
        let mut i = 0;
        while i < plain.len() {
            keys[plain.as_bytes()[i] as usize] = Some((base + i as u16, false));
            keys[shifted.as_bytes()[i] as usize] = Some((base + i as u16, true));
            i += 1;
        }
        row += 1;
    }
    keys[13] = Some((0x1c, false));
    keys[10] = keys[13];
    keys[9] = Some((0x0f, false));
    keys[32] = Some((0x39, false));
    keys
};

fn scan(c: char) -> Option<(u16, bool)> {
    US_KEYS.get(c as usize).copied().flatten()
}

fn event(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

fn events(c: char, remote: bool) -> Result<([INPUT; 4], usize), String> {
    let mut batch = [INPUT::default(); 4];
    let n = if remote {
        let (key, shift) = scan(c).ok_or("Unsupported remote key")?;
        const UP: u32 = KEYEVENTF_KEYUP;
        let keys: &[(u16, u32)] = if shift {
            &[(0x2a, 0), (key, 0), (key, UP), (0x2a, UP)]
        } else {
            &[(key, 0), (key, UP)]
        };
        for (slot, &(code, up)) in batch.iter_mut().zip(keys) {
            *slot = event(0, code, KEYEVENTF_SCANCODE | up);
        }
        keys.len()
    } else if c == '\n' {
        batch[0] = event(VK_RETURN, 0, 0);
        batch[1] = event(VK_RETURN, 0, KEYEVENTF_KEYUP);
        2
    } else {
        let mut buf = [0; 2];
        let units = c.encode_utf16(&mut buf);
        for (i, unit) in units.iter().enumerate() {
            batch[2 * i] = event(0, *unit, KEYEVENTF_UNICODE);
            batch[2 * i + 1] = event(0, *unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
        }
        units.len() * 2
    };
    Ok((batch, n))
}

fn send(c: char, remote: bool) -> Result<(), String> {
    let (batch, n) = events(c, remote)?;
    let sent = unsafe { SendInput(n as u32, batch.as_ptr(), size_of::<INPUT>() as i32) } as usize;
    if sent == n {
        return Ok(());
    }
    let err = io::Error::last_os_error();
    let (pending, len) = pending_releases(&batch[..sent]);
    if len > 0 {
        unsafe {
            SendInput(len as u32, pending.as_ptr(), size_of::<INPUT>() as i32);
        }
    }
    Err(format!(
        "Windows accepted {sent}/{n} events ({err}). Check target permissions."
    ))
}

fn pending_releases(accepted: &[INPUT]) -> ([INPUT; 2], usize) {
    // Every built batch releases pressed keys in stack order, including surrogate pairs.
    let mut pending = [INPUT::default(); 2];
    let mut len = 0;
    for input in accepted {
        let mut key = unsafe { input.Anonymous.ki };
        if key.dwFlags & KEYEVENTF_KEYUP != 0 {
            len -= 1;
        } else {
            key.dwFlags |= KEYEVENTF_KEYUP;
            pending[len] = event(key.wVk, key.wScan, key.dwFlags);
            len += 1;
        }
    }
    pending[..len].reverse();
    (pending, len)
}

#[derive(Debug)]
pub struct Outcome(pub Status, pub String);
impl Outcome {
    fn stopped(msg: &str) -> Self {
        Self(Status::Stopped, format!("Stopped: {msg}"))
    }
}

#[derive(PartialEq, Eq)]
enum Phase {
    Release,
    Activate(u8),
    Delay,
    Type,
}

pub struct Job {
    target: Target,
    text: Arc<str>,
    offset: usize,
    phase: Phase,
    shortcut: u32,
    start: Duration,
    interval: Duration,
    append: bool,
    remote: bool,
    pub due: Instant,
}

impl Job {
    pub fn new(
        target: Target,
        text: Arc<str>,
        shortcut: u32,
        start: u32,
        interval: u32,
        append: bool,
        remote: bool,
    ) -> Result<Self, String> {
        if text.trim().is_empty() {
            return Err("Textbox is empty".into());
        }
        if remote {
            if let Some(i) = text.chars().position(|c| scan(c).is_none()) {
                return Err(format!(
                    "Unsupported character at position {}. Use Unicode mode.",
                    i + 1
                ));
            }
            if caps_lock() {
                return Err("Turn off Caps Lock on both computers for remote typing.".into());
            }
        }
        Ok(Self {
            target,
            text,
            offset: 0,
            phase: Phase::Release,
            shortcut,
            start: Duration::from_millis(if remote { start.max(1500) } else { start }.into()),
            interval: Duration::from_millis(
                if remote { interval.max(50) } else { interval }.into(),
            ),
            append,
            remote,
            due: Instant::now(),
        })
    }
    fn advance(&mut self) -> Result<bool, Outcome> {
        let now = Instant::now();
        match self.phase {
            Phase::Release | Phase::Activate(_) => {
                if !Target::external(self.target.window).is_some_and(|w| self.target.same_window(w))
                {
                    return Err(Outcome::stopped("Target window closed"));
                }
                let current = Target::foreground();
                if current.is_some_and(|w| !self.target.same_window(w)) {
                    return Err(Outcome::stopped("Another target was selected"));
                }
                if self.phase == Phase::Release
                    && self.shortcut != 0
                    && held_shortcut(self.shortcut)
                {
                    self.due = now + Duration::from_millis(10);
                    return Ok(false);
                }
                if current.is_some() {
                    self.phase = Phase::Delay;
                    self.due = now + self.start;
                } else {
                    let attempt = match self.phase {
                        Phase::Activate(n) => n,
                        _ => 0,
                    };
                    if attempt >= 20 {
                        return Err(Outcome::stopped("Could not activate target"));
                    }
                    if attempt == 0 || attempt == 10 {
                        unsafe {
                            if IsIconic(self.target.window) != 0 {
                                ShowWindowAsync(self.target.window, SW_RESTORE);
                            }
                            SetForegroundWindow(self.target.window);
                        }
                    }
                    self.phase = Phase::Activate(attempt + 1);
                    self.due = now + Duration::from_millis(25);
                }
            }
            Phase::Delay | Phase::Type => {
                return self.type_next(Target::foreground(), send_checked);
            }
        }
        Ok(false)
    }

    fn type_next(
        &mut self,
        active: Option<Target>,
        emit: impl FnOnce(char, bool) -> Result<(), Outcome>,
    ) -> Result<bool, Outcome> {
        self.target.check(active)?;
        self.phase = Phase::Type;
        let key = next_key(&self.text, &mut self.offset);
        if let Some(c) = key.or(self.append.then_some('\n')) {
            emit(c, self.remote)?;
        }
        self.due = Instant::now() + self.interval;
        Ok(key.is_none())
    }

    pub fn tick(&mut self) -> Option<Outcome> {
        match self.advance() {
            Ok(false) => None,
            Ok(true) => Some(Outcome(
                Status::Completed,
                "Input sent; verify text in the target window".into(),
            )),
            Err(reason) => Some(reason),
        }
    }
}

fn send_checked(c: char, remote: bool) -> Result<(), Outcome> {
    if remote
        && (caps_lock()
            || [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
                .into_iter()
                .any(down))
    {
        return Err(Outcome::stopped(
            "Release modifier keys and turn off Caps Lock",
        ));
    }
    send(c, remote).map_err(|e| Outcome(Status::Failed, e))
}

fn next_key(text: &str, offset: &mut usize) -> Option<char> {
    let c = text[*offset..].chars().next()?;
    *offset += c.len_utf8();
    if c == '\r' {
        if text[*offset..].starts_with('\n') {
            *offset += 1;
        }
        Some('\n')
    } else {
        Some(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_batches_release_exactly_the_keys_still_down() {
        for (c, remote, expected) in [
            (
                'A',
                true,
                [vec![], vec![0x2a], vec![0x1e, 0x2a], vec![0x2a], vec![]],
            ),
            (
                '😀',
                false,
                [vec![], vec![0xd83d], vec![], vec![0xde00], vec![]],
            ),
        ] {
            let (batch, _) = events(c, remote).unwrap();
            for (n, expected) in expected.iter().enumerate() {
                let (releases, count) = pending_releases(&batch[..n]);
                let codes: Vec<_> = releases[..count]
                    .iter()
                    .map(|e| unsafe {
                        assert_ne!(e.Anonymous.ki.dwFlags & KEYEVENTF_KEYUP, 0);
                        e.Anonymous.ki.wScan
                    })
                    .collect();
                assert_eq!(&codes, expected);
            }
        }
    }
    #[test]
    fn focus_guard_runs_before_each_character_and_final_enter() {
        let target = Target {
            window: 1usize as HWND,
            focus: 2usize as HWND,
            process: 3,
            thread: 4,
        };
        for changed in [
            None,
            Some(Target {
                window: 5usize as HWND,
                ..target
            }),
            Some(Target {
                focus: 3usize as HWND,
                ..target
            }),
            Some(Target {
                focus: ptr::null_mut(),
                ..target
            }),
            Some(Target {
                process: 5,
                ..target
            }),
            Some(Target {
                thread: 5,
                ..target
            }),
        ] {
            let mut job = Job::new(target, "x".into(), 0, 0, 0, true, false).unwrap();
            assert!(matches!(
                job.type_next(Some(target), |c, _| {
                    assert_eq!(c, 'x');
                    Ok(())
                }),
                Ok(false)
            ));
            assert!(matches!(
                job.type_next(changed, |_, _| panic!(
                    "unexpected Enter after focus change"
                )),
                Err(Outcome(Status::Stopped, _))
            ));
        }
    }
    #[test]
    fn completed_and_failed_runs_preserve_event_order() {
        let target = Target {
            window: 1usize as HWND,
            focus: ptr::null_mut(),
            process: 2,
            thread: 3,
        };
        for append in [true, false] {
            let mut job = Job::new(target, "中\r\n😀".into(), 0, 0, 0, append, false).unwrap();
            let mut output = String::new();
            for step in 0..4 {
                let complete = job
                    .type_next(Some(target), |c, _| {
                        output.push(c);
                        Ok(())
                    })
                    .unwrap();
                assert_eq!(complete, step == 3);
            }
            assert_eq!(output, if append { "中\n😀\n" } else { "中\n😀" });
        }
        let mut job = Job::new(target, "abc".into(), 0, 0, 0, false, false).unwrap();
        assert!(matches!(
            job.type_next(Some(target), |_, _| Err(Outcome(
                Status::Failed,
                "denied".into()
            ))),
            Err(Outcome(Status::Failed, _))
        ));
    }
    #[test]
    fn newlines_and_unicode_scalars() {
        let text = "a\r\n😀\r中\n\t";
        let mut off = 0;
        let keys: String = std::iter::from_fn(|| next_key(text, &mut off)).collect();
        assert_eq!(keys, "a\n😀\n中\n\t");
        assert_eq!(off, text.len());
        let (batch, n) = events('😀', false).unwrap();
        assert_eq!(n, 4);
        let codes: Vec<_> = batch
            .iter()
            .map(|e| unsafe { (e.Anonymous.ki.wScan, e.Anonymous.ki.dwFlags) })
            .collect();
        assert_eq!(codes, [(0xd83d, 4), (0xd83d, 6), (0xde00, 4), (0xde00, 6)]);
        assert_eq!(
            unsafe { events('\n', false).unwrap().0[0].Anonymous.ki.wVk },
            VK_RETURN
        );
    }
    #[test]
    fn remote_us_layout_is_complete_and_unique() {
        let mut keys = std::collections::HashSet::new();
        for c in ' '..='~' {
            assert!(keys.insert(scan(c).unwrap()));
        }
        for (c, code, shift) in [
            ('@', 3, true),
            ('A', 0x1e, true),
            ('\\', 0x2b, false),
            ('~', 0x29, true),
            ('\t', 0x0f, false),
            ('\n', 0x1c, false),
        ] {
            assert_eq!(scan(c), Some((code, shift)));
        }
        let (events, n) = events('A', true).unwrap();
        assert_eq!(n, 4);
        let codes: Vec<_> = events
            .iter()
            .map(|e| unsafe { (e.Anonymous.ki.wScan, e.Anonymous.ki.dwFlags) })
            .collect();
        assert_eq!(codes, [(0x2a, 8), (0x1e, 8), (0x1e, 10), (0x2a, 10)]);
    }
    #[test]
    fn target_failures_stop_before_input() {
        let target = Target {
            window: ptr::null_mut(),
            focus: ptr::null_mut(),
            thread: 0,
            process: 0,
        };
        assert!(
            Job::new(target, "x中".into(), 0, 0, 0, false, true)
                .err()
                .unwrap()
                .contains("position 2")
        );
        assert!(Job::new(target, " \t".into(), 0, 0, 0, false, false).is_err());
        let mut job = Job::new(target, "data".into(), 0, 0, 0, false, false).unwrap();
        assert!(matches!(job.tick(), Some(Outcome(Status::Stopped, _))));
        assert_eq!(job.offset, 0);
        assert!(Target::external(target.window).is_none());
    }
}
