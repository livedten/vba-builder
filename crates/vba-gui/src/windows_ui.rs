//! Win32 UI boundary. HWNDs and Win32 buffers are used only on the GUI thread;
//! no raw pointers are shared with the worker or the CLI.
use crate::operations::{self, OPERATIONS};
use std::{
    cell::RefCell,
    ffi::OsString,
    os::windows::{ffi::OsStringExt, process::CommandExt},
    process::Command,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver, TryRecvError},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    Graphics::Gdi::{COLOR_WINDOW, DEFAULT_GUI_FONT, GetStockObject},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::EnableWindow, WindowsAndMessaging::*},
};

const SELECT: i32 = 100;
const RUN: i32 = 101;
const LOG: i32 = 102;
const LABEL: i32 = 110;
const FIELD: i32 = 120;
const TIMER: usize = 1;
const CREATE_NO_WINDOW: u32 = 0x08000000;
thread_local! {
    static WORK: RefCell<Option<Receiver<String>>> = const { RefCell::new(None) };
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

// SAFETY: All HWNDs belong to this UI thread. The class/name buffers remain
// live for the duration of synchronous Win32 calls. IDs are integer handles.
fn child(parent: HWND, class: &str, title: &str, style: u32, rect: [i32; 4], id: i32) -> HWND {
    let c = wide(class);
    let t = wide(title);
    unsafe {
        let w = CreateWindowExW(
            0,
            c.as_ptr(),
            t.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            rect[0],
            rect[1],
            rect[2],
            rect[3],
            parent,
            id as usize as _,
            GetModuleHandleW(null()),
            null(),
        );
        if !w.is_null() {
            SendMessageW(w, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as usize, 1);
        }
        w
    }
}
fn control(parent: HWND, id: i32) -> HWND {
    // SAFETY: parent is the live top-level window.
    unsafe { GetDlgItem(parent, id) }
}
fn set_text(parent: HWND, id: i32, text: &str) {
    let text = wide(text);
    // SAFETY: synchronous call, live null-terminated UTF-16 buffer.
    unsafe {
        SetWindowTextW(control(parent, id), text.as_ptr());
    }
}
fn selection(parent: HWND) -> Option<usize> {
    // SAFETY: fixed combo-box control, no pointer argument.
    let index = unsafe { SendMessageW(control(parent, SELECT), CB_GETCURSEL, 0, 0) };
    usize::try_from(index)
        .ok()
        .filter(|i| *i < OPERATIONS.len())
}
fn update_fields(parent: HWND) {
    let Some(i) = selection(parent) else {
        return;
    };
    for n in 0..5 {
        let text = OPERATIONS[i].fields.get(n).copied().unwrap_or("");
        set_text(parent, LABEL + n as i32, text);
        set_text(parent, FIELD + n as i32, "");
        // SAFETY: edit/label controls owned by this window.
        unsafe {
            ShowWindow(
                control(parent, LABEL + n as i32),
                if text.is_empty() { SW_HIDE } else { SW_SHOW },
            );
            ShowWindow(
                control(parent, FIELD + n as i32),
                if text.is_empty() { SW_HIDE } else { SW_SHOW },
            );
        }
    }
}
fn read_field(parent: HWND, id: i32) -> OsString {
    let mut buffer = vec![0u16; 32768];
    // SAFETY: writable buffer length is passed explicitly; no pointer escapes.
    let n = unsafe {
        GetWindowTextW(
            control(parent, id),
            buffer.as_mut_ptr(),
            buffer.len() as i32,
        )
    };
    OsString::from_wide(&buffer[..n.max(0) as usize])
}
fn busy(parent: HWND, active: bool) {
    // SAFETY: controls belong to UI thread.
    unsafe {
        for id in [
            SELECT,
            RUN,
            FIELD,
            FIELD + 1,
            FIELD + 2,
            FIELD + 3,
            FIELD + 4,
        ] {
            EnableWindow(control(parent, id), i32::from(!active));
        }
    }
}

fn start(parent: HWND) {
    if WORK.with(|w| w.borrow().is_some()) {
        return;
    }
    let Some(index) = selection(parent) else {
        return;
    };
    let values: Vec<_> = (0..OPERATIONS[index].fields.len())
        .map(|i| read_field(parent, FIELD + i as i32))
        .collect();
    let args = match operations::args(index, &values) {
        Ok(v) => v,
        Err(e) => {
            set_text(parent, LOG, e);
            return;
        }
    };
    let cli = match std::env::current_exe()
        .ok()
        .and_then(|gui| operations::sibling_cli(&gui).ok())
    {
        Some(p) if p.is_file() => p,
        _ => {
            set_text(parent, LOG, "vba-builder.exe must be next to this GUI.");
            return;
        }
    };
    let (tx, rx) = mpsc::channel();
    // SAFETY: timer belongs to parent, no callback pointer or external data.
    if unsafe { SetTimer(parent, TIMER, 100, None) } == 0 {
        set_text(parent, LOG, "Unable to start UI timer.");
        return;
    }
    WORK.with(|w| *w.borrow_mut() = Some(rx));
    busy(parent, true);
    set_text(parent, LOG, "Running local structural operation...");
    let launched = std::thread::Builder::new().spawn(move || {
        let result = Command::new(cli)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let log = match result {
            Ok(out) => {
                let mut log = format!("Exit status: {}\r\n\r\n", out.status);
                for bytes in [&out.stdout, &out.stderr] {
                    let end = bytes.len().min(120_000);
                    log.push_str(
                        &String::from_utf8_lossy(&bytes[..end])
                            .replace("\r\n", "\n")
                            .replace('\n', "\r\n"),
                    );
                    if end < bytes.len() {
                        log.push_str("\r\n[Display truncated]\r\n");
                    }
                }
                log
            }
            Err(e) => format!("Unable to start CLI: {e}"),
        };
        let _ = tx.send(log);
    });
    if let Err(e) = launched {
        WORK.with(|w| *w.borrow_mut() = None);
        // SAFETY: timer created above on this window.
        unsafe {
            KillTimer(parent, TIMER);
        }
        busy(parent, false);
        set_text(parent, LOG, &format!("Unable to start worker: {e}"));
    }
}
fn poll(parent: HWND) {
    let result = WORK.with(|w| {
        let mut slot = w.borrow_mut();
        let r = match slot.as_ref()?.try_recv() {
            Ok(s) => s,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => "Worker disconnected.".into(),
        };
        *slot = None;
        Some(r)
    });
    if let Some(log) = result {
        // SAFETY: timer created by start on this window.
        unsafe {
            KillTimer(parent, TIMER);
        }
        busy(parent, false);
        set_text(parent, LOG, &log);
    }
}
fn init(parent: HWND) -> bool {
    let header = child(
        parent,
        "STATIC",
        "VBA Builder — native Windows x64 preview",
        0,
        [20, 16, 650, 24],
        0,
    );
    let help = child(
        parent,
        "STATIC",
        "Local files only. No macro execution. New outputs only; native host tests pending.",
        0,
        [20, 45, 650, 24],
        0,
    );
    let combo = child(
        parent,
        "COMBOBOX",
        "",
        WS_TABSTOP | CBS_DROPDOWNLIST as u32,
        [20, 78, 650, 450],
        SELECT,
    );
    if [header, help, combo].iter().any(|w| w.is_null()) {
        return false;
    }
    for op in OPERATIONS {
        let title = wide(op.title);
        // SAFETY: combo copies the live buffer during the synchronous call.
        if unsafe { SendMessageW(combo, CB_ADDSTRING, 0, title.as_ptr() as LPARAM) } < 0 {
            return false;
        }
    }
    for i in 0..5 {
        let y = 120 + i * 38;
        let label = child(parent, "STATIC", "", 0, [20, y + 4, 165, 25], LABEL + i);
        let field = child(
            parent,
            "EDIT",
            "",
            WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
            [185, y, 485, 28],
            FIELD + i,
        );
        if label.is_null() || field.is_null() {
            return false;
        }
    }
    let button = child(
        parent,
        "BUTTON",
        "Run operation",
        WS_TABSTOP,
        [20, 322, 170, 34],
        RUN,
    );
    let output = child(
        parent,
        "EDIT",
        "Select an operation and enter local paths.",
        WS_BORDER | WS_VSCROLL | WS_TABSTOP | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32,
        [20, 370, 650, 210],
        LOG,
    );
    if button.is_null() || output.is_null() {
        return false;
    }
    // SAFETY: combo belongs to this window.
    unsafe {
        SendMessageW(combo, CB_SETCURSEL, 0, 0);
    }
    update_fields(parent);
    true
}

unsafe extern "system" fn window_proc(parent: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            if init(parent) {
                0
            } else {
                -1
            }
        }
        WM_COMMAND => {
            let id = (wp & 0xffff) as i32;
            let notification = ((wp >> 16) & 0xffff) as u32;
            if id == SELECT && notification == CBN_SELCHANGE {
                update_fields(parent);
            }
            if id == RUN && notification == BN_CLICKED {
                start(parent);
            }
            0
        }
        WM_TIMER if wp == TIMER => {
            poll(parent);
            0
        }
        WM_CLOSE if WORK.with(|w| w.borrow().is_some()) => {
            // Keep the worker alive until it has finished writing the new file.
            0
        }
        WM_DESTROY => {
            // SAFETY: called by Windows when the top-level window is destroyed.
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        // SAFETY: all unhandled Win32 messages are forwarded unchanged.
        _ => unsafe { DefWindowProcW(parent, msg, wp, lp) },
    }
}

pub fn run(smoke: bool) -> bool {
    let name = wide("VbaBuilderNativeWindow");
    let title = wide(&format!("VBA Builder {}", env!("CARGO_PKG_VERSION")));
    // SAFETY: window class and title strings remain live during registration
    // and creation; Win32 owns the returned HWND and the message loop.
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_WINDOW as usize + 1) as _,
            lpszMenuName: null(),
            lpszClassName: name.as_ptr(),
        };
        if RegisterClassW(&class) == 0 {
            return false;
        }
        let window = CreateWindowExW(
            0,
            name.as_ptr(),
            title.as_ptr(),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            710,
            640,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            return false;
        }
        // Exercise actual Win32 control creation on CI without opening a
        // visible desktop window, running the CLI or touching user files.
        if smoke {
            let ok = !control(window, SELECT).is_null()
                && !control(window, RUN).is_null()
                && !control(window, LOG).is_null()
                && selection(window) == Some(0);
            DestroyWindow(window);
            return ok;
        }
        ShowWindow(window, SW_SHOW);
        let mut msg: MSG = std::mem::zeroed();
        loop {
            let result = GetMessageW(&mut msg, null_mut(), 0, 0);
            if result <= 0 {
                return result == 0;
            }
            if IsDialogMessageW(window, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
