use std::{io, ptr};

use windows_sys::Win32::{
    Foundation::{GlobalFree, HWND, LPARAM},
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        Ole::CF_UNICODETEXT,
        Threading::GetCurrentThreadId,
    },
    UI::{
        Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT},
        WindowsAndMessaging::{
            EnumThreadWindows, GWL_STYLE, GetWindowLongW, GetWindowTextW, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongW, SetWindowPos,
            WS_MAXIMIZEBOX, WS_THICKFRAME,
        },
    },
};

pub fn is_shift_down() -> bool {
    // SAFETY: GetKeyState has no preconditions; the high bit marks the key as down.
    unsafe { GetKeyState(i32::from(VK_SHIFT)) < 0 }
}

pub fn copy_text(text: &str) -> io::Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let size = std::mem::size_of_val(wide.as_slice());

    // SAFETY: The buffer is sized for `wide`, locked before writing, and ownership passes to the
    // clipboard only when SetClipboardData succeeds; otherwise it is freed here.
    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            return Err(io::Error::last_os_error());
        }
        let result = (|| {
            if EmptyClipboard() == 0 {
                return Err(io::Error::last_os_error());
            }
            let memory = GlobalAlloc(GMEM_MOVEABLE, size);
            if memory.is_null() {
                return Err(io::Error::last_os_error());
            }
            let target = GlobalLock(memory).cast::<u16>();
            if target.is_null() {
                let error = io::Error::last_os_error();
                GlobalFree(memory);
                return Err(error);
            }
            ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len());
            GlobalUnlock(memory);

            if SetClipboardData(u32::from(CF_UNICODETEXT), memory).is_null() {
                let error = io::Error::last_os_error();
                GlobalFree(memory);
                return Err(error);
            }
            Ok(())
        })();
        CloseClipboard();
        result
    }
}

/// Removes the maximize button and resize border from this thread's window titled `title`.
///
/// Reactor 0.101.0 can turn off the presenter's maximize but not its resizing, so the native
/// style is changed directly.
pub fn lock_window_size(title: &str) -> bool {
    struct Search {
        title: Vec<u16>,
        found: HWND,
    }

    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> i32 {
        // SAFETY: `data` is the `Search` passed to EnumThreadWindows below.
        let search = unsafe { &mut *(data as *mut Search) };
        let mut buffer = [0u16; 64];
        // SAFETY: The buffer length is passed alongside the buffer.
        let length = unsafe { GetWindowTextW(window, buffer.as_mut_ptr(), buffer.len() as i32) };
        if buffer[..length.max(0) as usize] == search.title[..] {
            search.found = window;
            return 0;
        }
        1
    }

    let mut search = Search {
        title: title.encode_utf16().collect(),
        found: ptr::null_mut(),
    };
    // SAFETY: `search` outlives the synchronous enumeration; the style calls take a live HWND.
    unsafe {
        EnumThreadWindows(
            GetCurrentThreadId(),
            Some(visit),
            &mut search as *mut Search as LPARAM,
        );
        if search.found.is_null() {
            return false;
        }
        let style = GetWindowLongW(search.found, GWL_STYLE) as u32;
        SetWindowLongW(
            search.found,
            GWL_STYLE,
            (style & !(WS_MAXIMIZEBOX | WS_THICKFRAME)) as i32,
        );
        SetWindowPos(
            search.found,
            ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        ) != 0
    }
}
