use super::{Dialog, id::*, wide};
use std::ptr::null_mut;
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{Controls::*, WindowsAndMessaging::*},
    },
    core::w,
};

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}
const INK: COLORREF = rgb(24, 40, 61);
const MUTED: COLORREF = rgb(81, 101, 125);
const BLUE: COLORREF = rgb(24, 88, 190);
const BORDER: COLORREF = rgb(199, 211, 226);
const LIGHT: COLORREF = rgb(241, 245, 250);
const WHITE: COLORREF = rgb(255, 255, 255);

pub struct Fonts(Vec<HFONT>);

impl Fonts {
    pub fn apply(ui: Dialog) -> Self {
        let mut fonts = Vec::new();
        let mut base = LOGFONTW::default();
        unsafe {
            if GetObjectW(
                ui.message(PREVIEW, WM_GETFONT, 0, 0) as _,
                size_of::<LOGFONTW>() as i32,
                (&raw mut base).cast(),
            ) == 0
            {
                return Self(fonts);
            }
        }
        let mut create = |face: &str, percent: i32, weight: i32, controls: &[i32]| {
            let mut font = base;
            font.lfHeight = (base.lfHeight * percent - 50) / 100;
            font.lfWeight = weight;
            let name = wide(face);
            font.lfFaceName[..name.len()].copy_from_slice(&name);
            let handle = unsafe { CreateFontIndirectW(&font) };
            if !handle.is_null() {
                fonts.push(handle);
                for &id in controls {
                    ui.message(id, WM_SETFONT, handle as usize, 0);
                }
            }
            handle
        };
        create("Segoe UI", 136, 600, &[HEADING, PANEL_TITLE]);
        create(
            "Segoe UI",
            105,
            600,
            &[TYPE_TEXT, STOP, HOTKEY_TITLE, HISTORY_TITLE],
        );
        create("Consolas", 115, 400, &[PREVIEW]);
        let icons = create("Segoe MDL2 Assets", 107, 400, &[]);
        if !icons.is_null() {
            unsafe {
                SetPropW(ui.0, w!("TypeClipboard.IconFont"), icons);
            }
        }
        let pad = (-base.lfHeight / 2).max(3);
        let mut rect = RECT::default();
        unsafe {
            GetClientRect(ui.child(PREVIEW), &mut rect);
            InflateRect(&mut rect, -pad, -pad);
        }
        ui.message(PREVIEW, EM_SETRECT, 0, (&raw const rect) as isize);
        for id in [START_DELAY, KEY_DELAY, LIMIT, SEARCH] {
            ui.message(
                id,
                EM_SETMARGINS,
                (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                (pad | pad << 16) as isize,
            );
        }
        Self(fonts)
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for &handle in &self.0 {
            unsafe {
                DeleteObject(handle);
            }
        }
    }
}

// Keep the user's palette on contrast themes.
fn custom_colors() -> bool {
    unsafe {
        GetSysColor(COLOR_WINDOW) == WHITE
            && GetSysColor(COLOR_WINDOWTEXT) == 0
            && GetSysColor(COLOR_HIGHLIGHT) != 0
    }
}

pub fn background(dc: HDC, child: HWND) -> isize {
    unsafe {
        let id = GetDlgCtrlID(child);
        if matches!(id, START_DELAY | KEY_DELAY | LIMIT | SEARCH) && custom_colors() {
            SetBkColor(dc, LIGHT);
            SetTextColor(dc, INK);
            SetDCBrushColor(dc, LIGHT);
            return GetStockObject(DC_BRUSH) as isize;
        }
        let soft = matches!(
            id,
            COUNT_TEXT | STATUS | REMOTE_HINT | DETAILS | LIMIT_HELP | HOTKEY_HELP | EMPTY_STATE
        );
        let color = if !custom_colors() {
            GetSysColor(COLOR_WINDOWTEXT)
        } else if soft {
            MUTED
        } else {
            INK
        };
        SetTextColor(dc, color);
        SetBkColor(dc, GetSysColor(COLOR_WINDOW));
        GetSysColorBrush(COLOR_WINDOW) as isize
    }
}

fn history_entry(ui: Dialog, item: &DRAWITEMSTRUCT) {
    if item.itemID == u32::MAX {
        return;
    }
    let row = item.itemID as usize;
    let len = ui.message(ITEMS, LB_GETTEXTLEN, row, 0);
    if len <= 0 {
        return;
    }
    let mut text = vec![0u16; len as usize + 1];
    ui.message(ITEMS, LB_GETTEXT, row, text.as_mut_ptr() as isize);
    let Some(split) = text.iter().position(|&c| c == 10) else {
        return;
    };
    let dc = item.hDC;
    let mut bounds = item.rcItem;
    let selected = item.itemState & ODS_SELECTED != 0;
    let pad = (bounds.bottom - bounds.top) / 7;
    let flags = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX;
    unsafe {
        let (bg, fg, muted) = if !custom_colors() {
            let color = GetSysColor(if selected {
                COLOR_HIGHLIGHTTEXT
            } else {
                COLOR_WINDOWTEXT
            });
            (
                GetSysColor(if selected {
                    COLOR_HIGHLIGHT
                } else {
                    COLOR_WINDOW
                }),
                color,
                color,
            )
        } else if selected {
            (rgb(226, 238, 255), BLUE, INK)
        } else {
            (WHITE, INK, MUTED)
        };
        SetDCBrushColor(dc, bg);
        FillRect(dc, &bounds, GetStockObject(DC_BRUSH));
        if item.itemState & (ODS_FOCUS | ODS_NOFOCUSRECT) == ODS_FOCUS {
            DrawFocusRect(dc, &bounds);
        }
        InflateRect(&mut bounds, -pad, -pad / 2);
        let mut first = bounds;
        first.bottom = (bounds.top + bounds.bottom) / 2;
        bounds.top = first.bottom;
        SelectObject(dc, ui.message(ITEMS, WM_GETFONT, 0, 0) as HFONT);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, fg);
        DrawTextW(dc, text.as_ptr(), split as i32, &mut first, flags);
        SetTextColor(dc, muted);
        DrawTextW(dc, text[split + 1..].as_ptr(), -1, &mut bounds, flags);
    }
}

fn icon(id: i32) -> Option<char> {
    Some(match id {
        TYPE_TEXT => '\u{e768}',
        STOP => '\u{e71a}',
        HISTORY => '\u{e81c}',
        SETTINGS => '\u{e713}',
        REFRESH => '\u{e72c}',
        CLOSE_PANEL => '\u{e711}',
        MORE => '\u{e712}',
        _ => return None,
    })
}

pub fn draw(ui: Dialog, item: &DRAWITEMSTRUCT) -> isize {
    let dc = item.hDC;
    let id = item.CtlID as i32;
    let rect = item.rcItem;
    let disabled = item.itemState & ODS_DISABLED != 0;
    let pressed = item.itemState & ODS_SELECTED != 0;
    let system = !custom_colors();
    unsafe {
        let saved = SaveDC(dc);
        if saved == 0 {
            return 0;
        }
        FillRect(dc, &rect, GetSysColorBrush(COLOR_WINDOW));
        if item.CtlType == ODT_LISTBOX && id == ITEMS {
            history_entry(ui, item);
            RestoreDC(dc, saved);
            return 1;
        }
        if item.CtlType == ODT_STATIC
            && matches!(id, MAIN_LINE | FOOT_LINE | PANEL_LINE | PREF_LINE)
        {
            SetDCBrushColor(
                dc,
                if system {
                    GetSysColor(COLOR_WINDOWTEXT)
                } else {
                    rgb(220, 228, 238)
                },
            );
            let mut line = rect;
            if id == PANEL_LINE {
                line.right = line.left + 1;
            } else {
                line.bottom = line.top + 1;
            }
            FillRect(dc, &line, GetStockObject(DC_BRUSH));
            RestoreDC(dc, saved);
            return 1;
        }
        let (fill, stroke, fg) = if system {
            let bg = GetSysColor(if pressed {
                COLOR_HIGHLIGHT
            } else {
                COLOR_WINDOW
            });
            let fg = GetSysColor(if disabled {
                COLOR_GRAYTEXT
            } else if pressed {
                COLOR_HIGHLIGHTTEXT
            } else {
                COLOR_WINDOWTEXT
            });
            (bg, fg, fg)
        } else if disabled {
            (LIGHT, LIGHT, rgb(126, 141, 160))
        } else if id == TYPE_TEXT {
            let blue = if pressed { rgb(16, 63, 151) } else { BLUE };
            (blue, blue, WHITE)
        } else if id == STOP {
            let red = if pressed {
                rgb(154, 36, 38)
            } else {
                rgb(193, 49, 52)
            };
            (red, red, WHITE)
        } else if pressed {
            (rgb(225, 236, 252), BLUE, BLUE)
        } else if matches!(id, CLOSE_PANEL | REFRESH | MORE) {
            (WHITE, WHITE, MUTED)
        } else {
            (WHITE, BORDER, INK)
        };
        let height = rect.bottom - rect.top;
        let radius = height / 3;
        SelectObject(dc, GetStockObject(DC_PEN));
        SelectObject(dc, GetStockObject(DC_BRUSH));
        SetDCPenColor(dc, stroke);
        SetDCBrushColor(dc, fill);
        RoundRect(
            dc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius,
            radius,
        );
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, fg);
        let font = ui.message(id, WM_GETFONT, 0, 0) as HFONT;
        SelectObject(dc, font);
        let mut label = wide(&ui.text(id));
        let mut bounds = rect;
        let mut width = SIZE::default();
        GetTextExtentPoint32W(dc, label.as_ptr(), label.len() as i32 - 1, &mut width);
        let flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
        let symbol_font = GetPropW(ui.0, w!("TypeClipboard.IconFont"));
        if let Some(symbol) = icon(id)
            && !symbol_font.is_null()
        {
            let solo = id == CLOSE_PANEL;
            let space = height * 2 / 3;
            let mut glyph = rect;
            if solo {
                label.clear();
            } else if width.cx + space + 6 < rect.right - rect.left {
                glyph.left = (rect.left + rect.right - width.cx - space) / 2;
                glyph.right = glyph.left + height / 2;
                bounds.left += space;
            } else {
                glyph.right = glyph.left;
            }
            if glyph.right > glyph.left {
                SelectObject(dc, symbol_font);
                DrawTextW(dc, &(symbol as u16), 1, &mut glyph, flags);
                SelectObject(dc, font);
            }
        }
        if !label.is_empty() {
            InflateRect(&mut bounds, -3, 0);
            DrawTextW(dc, label.as_ptr(), -1, &mut bounds, flags);
        }
        if item.itemState & (ODS_FOCUS | ODS_NOFOCUSRECT) == ODS_FOCUS {
            let mut focus = rect;
            InflateRect(&mut focus, -4, -4);
            DrawFocusRect(dc, &focus);
        }
        RestoreDC(dc, saved);
    }
    1
}

// A narrow desktop shows the panel in place of the editor. Return to the
// same dialog coordinates on close, without accumulating DPI rounding.
pub fn move_side(ui: Dialog, controls: impl Iterator<Item = i32>, compact: bool) {
    unsafe {
        let mut offset = RECT {
            right: 340 - (340 - 228) / 2,
            ..Default::default()
        };
        MapDialogRect(ui.0, &mut offset);
        let dx = if compact { -offset.right } else { offset.right };
        for id in controls {
            let child = ui.child(id);
            let mut bounds = RECT::default();
            GetWindowRect(child, &mut bounds);
            let mut point = POINT {
                x: bounds.left,
                y: bounds.top,
            };
            ScreenToClient(ui.0, &mut point);
            SetWindowPos(
                child,
                null_mut(),
                point.x + dx,
                point.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

pub fn resize(ui: Dialog, expanded: bool) -> bool {
    unsafe {
        let mut units = RECT {
            left: 340,
            right: 568,
            ..Default::default()
        };
        let mut outer = RECT::default();
        let mut client = RECT::default();
        MapDialogRect(ui.0, &mut units);
        GetWindowRect(ui.0, &mut outer);
        GetClientRect(ui.0, &mut client);
        let frame = outer.right - outer.left - client.right;
        let height = outer.bottom - outer.top;
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        let known = GetMonitorInfoW(
            MonitorFromWindow(ui.0, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        ) != 0;
        let work = monitor.rcWork;
        let compact = expanded && known && units.right + frame > work.right - work.left;
        let width = frame
            + if expanded && !compact {
                units.right
            } else {
                units.left
            };
        let mut x = outer.left;
        let mut y = outer.top;
        if known {
            if !expanded && IsWindowVisible(ui.0) == 0 {
                x = work.left + (work.right - work.left - width) / 2;
            }
            x = x.clamp(work.left, (work.right - width).max(work.left));
            y = y.clamp(work.top, (work.bottom - height).max(work.top));
        }
        SetWindowPos(
            ui.0,
            null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        compact
    }
}
