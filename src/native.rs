use std::{
    io,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::ConvertSidToStringSidW, *},
    System::{DataExchange::*, Memory::*, Threading::*},
    UI::{
        Controls::{CheckDlgButton, IsDlgButtonChecked},
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::*,
    },
};

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

pub struct Handle(pub HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub fn single_instance() -> io::Result<Option<Handle>> {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = Handle(token);
        let mut bytes = 0;
        GetTokenInformation(token.0, TokenUser, null_mut(), 0, &mut bytes);
        if bytes == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut storage = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
        if GetTokenInformation(
            token.0,
            TokenUser,
            storage.as_mut_ptr().cast(),
            bytes,
            &mut bytes,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let sid = (*storage.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let mut sid_text = null_mut();
        if ConvertSidToStringSidW(sid, &mut sid_text) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut len = 0;
        while *sid_text.add(len) != 0 {
            len += 1;
        }
        let user = String::from_utf16_lossy(std::slice::from_raw_parts(sid_text, len));
        LocalFree(sid_text.cast());
        let handle = CreateMutexW(
            null(),
            0,
            wide(&format!("Global\\TypeClipboard-{user}")).as_ptr(),
        );
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let existed = GetLastError() == ERROR_ALREADY_EXISTS;
        let handle = Handle(handle);
        Ok((!existed).then_some(handle))
    }
}

struct Clipboard;
impl Clipboard {
    fn open(owner: HWND) -> io::Result<Self> {
        if unsafe { OpenClipboard(owner) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self)
        }
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

const UNICODE_TEXT: u32 = 13;
pub fn clipboard_text(owner: HWND) -> io::Result<Option<String>> {
    let _clipboard = Clipboard::open(owner)?;
    unsafe {
        if IsClipboardFormatAvailable(UNICODE_TEXT) == 0 {
            return Ok(None);
        }
        let handle = GetClipboardData(UNICODE_TEXT);
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let size = GlobalSize(handle);
        let data = GlobalLock(handle).cast::<u16>();
        if data.is_null() {
            return Err(io::Error::last_os_error());
        }
        let units = std::slice::from_raw_parts(data, size / 2);
        let len = units.iter().position(|&x| x == 0).unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..len]);
        GlobalUnlock(handle);
        Ok(Some(text))
    }
}

pub fn copy(owner: HWND, text: &str) -> io::Result<()> {
    let units = wide(text);
    let _clipboard = Clipboard::open(owner)?;
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2);
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let data = GlobalLock(handle);
        if !data.is_null() {
            std::ptr::copy_nonoverlapping(units.as_ptr(), data.cast(), units.len());
            GlobalUnlock(handle);
            if EmptyClipboard() != 0 && !SetClipboardData(UNICODE_TEXT, handle).is_null() {
                return Ok(());
            }
        }
        let err = io::Error::last_os_error();
        GlobalFree(handle);
        Err(err)
    }
}

#[derive(Default)]
pub struct ClipboardCache {
    sequence: Option<u32>,
    content: Option<String>,
}
impl ClipboardCache {
    pub fn invalidate(&mut self) {
        self.sequence = None;
    }
    pub fn refresh(
        &mut self,
        seq: u32,
        force: bool,
        read: impl FnOnce() -> io::Result<Option<String>>,
    ) -> io::Result<Option<&str>> {
        if !force && seq != 0 && self.sequence == Some(seq) {
            return Ok(None);
        }
        let text = read()?;
        self.sequence = Some(seq);
        if !force && text == self.content {
            return Ok(None);
        }
        self.content = text;
        Ok(Some(self.content.as_deref().unwrap_or("")))
    }
}

#[derive(Clone, Copy)]
pub struct Dialog(pub HWND);
impl Dialog {
    pub fn child(self, id: i32) -> HWND {
        unsafe { GetDlgItem(self.0, id) }
    }
    pub fn set(self, id: i32, s: &str) {
        unsafe {
            SetDlgItemTextW(self.0, id, wide(s).as_ptr());
        }
    }
    pub fn text(self, id: i32) -> String {
        let hwnd = self.child(id);
        unsafe {
            let mut buf = vec![0u16; GetWindowTextLengthW(hwnd) as usize + 1];
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            String::from_utf16_lossy(&buf[..n as usize])
        }
    }
    pub fn enable(self, id: i32, on: bool) {
        unsafe {
            EnableWindow(self.child(id), on.into());
        }
    }
    pub fn check(self, id: i32, on: bool) {
        unsafe {
            CheckDlgButton(self.0, id, on.into());
        }
    }
    pub fn checked(self, id: i32) -> bool {
        unsafe { IsDlgButtonChecked(self.0, id) == 1 }
    }
    pub fn focus(self, id: i32) {
        unsafe {
            SetFocus(self.child(id));
        }
    }
    pub fn message(self, id: i32, msg: u32, w: usize, l: isize) -> isize {
        unsafe { SendDlgItemMessageW(self.0, id, msg, w, l) }
    }
    pub fn confirm(self, prompt: &str) -> bool {
        unsafe {
            MessageBoxW(
                self.0,
                wide(prompt).as_ptr(),
                wide("Type History").as_ptr(),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
            ) == IDYES
        }
    }
    pub fn num(self, id: i32, max: u32) -> Result<u32, String> {
        self.text(id)
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|n| *n <= max)
            .ok_or_else(|| format!("Enter a value from 0 to {max}."))
    }
}

pub fn register(hwnd: HWND, id: i32, code: u32) -> io::Result<()> {
    let mods = code >> 16;
    let flags = (if mods & 1 != 0 { MOD_SHIFT } else { 0 })
        | (if mods & 2 != 0 { MOD_CONTROL } else { 0 })
        | (if mods & 4 != 0 { MOD_ALT } else { 0 })
        | MOD_NOREPEAT;
    if unsafe { RegisterHotKey(hwnd, id, flags, code & 0xffff) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub fn key_name(code: u32) -> String {
    let mut name = String::new();
    for (mask, s) in [(2, "Ctrl+"), (4, "Alt+"), (1, "Shift+")] {
        if code >> 16 & mask != 0 {
            name.push_str(s);
        }
    }
    let key = code & 0xffff;
    let scan = unsafe { MapVirtualKeyW(key, MAPVK_VK_TO_VSC_EX) };
    let mut buf = [0u16; 64];
    let bits = ((scan & 255) << 16) | if scan >> 8 != 0 { 1 << 24 } else { 0 };
    let len = unsafe { GetKeyNameTextW(bits as i32, buf.as_mut_ptr(), 64) };
    if len > 0 {
        name.push_str(&String::from_utf16_lossy(&buf[..len as usize]));
    } else {
        name.push_str(&format!("VK {key:02X}"));
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipboard_preserves_edits_and_retries_busy_reads() {
        let mut c = ClipboardCache::default();
        assert_eq!(
            c.refresh(8, false, || Ok(Some("abc".into()))).unwrap(),
            Some("abc")
        );
        for _ in 0..1000 {
            assert_eq!(
                c.refresh(8, false, || panic!("duplicate read")).unwrap(),
                None
            );
        }
        assert_eq!(
            c.refresh(9, false, || Ok(Some("abc".into()))).unwrap(),
            None
        );
        assert_eq!(
            c.refresh(9, true, || Ok(Some("abc".into()))).unwrap(),
            Some("abc")
        );
        c.invalidate();
        assert!(
            c.refresh(9, false, || Err(io::Error::other("busy")))
                .is_err()
        );
        assert_eq!(c.refresh(9, false, || Ok(None)).unwrap(), Some(""));
        for s in ["one", "two"] {
            assert_eq!(c.refresh(0, false, || Ok(Some(s.into()))).unwrap(), Some(s));
        }
    }
}
