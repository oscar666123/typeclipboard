#![windows_subsystem = "windows"]

mod app;
mod input;
mod native;
mod store;

use std::{io, ptr::null_mut};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn run() -> io::Result<()> {
    let _instance = native::single_instance()?
        .ok_or_else(|| io::Error::other("Type Clipboard is already running for this user."))?;
    unsafe {
        SetProcessDPIAware();
    }
    app::App::open(store::Paths::user()?)?.run()
}

fn main() {
    if let Err(error) = run() {
        unsafe {
            MessageBoxW(
                null_mut(),
                native::wide(&error.to_string()).as_ptr(),
                native::wide("Type Clipboard").as_ptr(),
                MB_ICONWARNING,
            );
        }
    }
}
