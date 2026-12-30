//! Win32 UI boundary. HWNDs and Win32 buffers are used only on the GUI thread;
//! no raw pointers are shared with the worker or the CLI.
use crate::operations::{self, FieldKind, Language, OPERATIONS, scale};
use std::{
    cell::{Cell, RefCell},
    ffi::{OsStr, OsString},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        process::CommandExt,
    },
    process::Command,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver, TryRecvError},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Globalization::GetUserDefaultUILanguage,
    Graphics::Gdi::{
        COLOR_WINDOW, CreateFontW, DEFAULT_CHARSET, DEFAULT_GUI_FONT, DeleteObject, FW_NORMAL,
        GetStockObject, HFONT,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, Input::KeyboardAndMouse::EnableWindow, WindowsAndMessaging::*},
};

const SELECT: i32 = 100;
const RUN: i32 = 101;
const LOG: i32 = 102;
const LABEL: i32 = 110;
const FIELD: i32 = 120;
const BROWSE: i32 = 130;
const LANGUAGE: i32 = 140;
const HEADER: i32 = 141;
const HELP: i32 = 142;
const TIMER: usize = 1;
const WINDOW_STYLE: u32 = WS_OVERLAPPEDWINDOW;
const CLIENT_W: i32 = 740;
const CLIENT_H: i32 = 600;
const CREATE_NO_WINDOW: u32 = 0x08000000;
thread_local! {
    static LANG: Cell<Language> = const { Cell::new(Language::English) };
    static FONT: Cell<HFONT> = const { Cell::new(null_mut()) };
    static WORK: RefCell<Option<Receiver<RunResult>>> = const { RefCell::new(None) };
    static LAST_RESULT: Cell<Option<bool>> = const { Cell::new(None) };
}

struct RunResult {
    ok: bool,
    log: String,
}

fn language() -> Language {
    LANG.with(Cell::get)
}
fn tr(en: &'static str, ru: &'static str) -> &'static str {
    language().text(en, ru)
}
fn dpi(parent: HWND) -> u32 {
    // SAFETY: live window; zero indicates an invalid handle.
    match unsafe { GetDpiForWindow(parent) } {
        0 => 96,
        v => v,
    }
}
fn set_os_text(parent: HWND, id: i32, text: &OsStr) {
    let text: Vec<u16> = text.encode_wide().chain([0]).collect();
    // SAFETY: synchronous call, live null-terminated UTF-16 buffer.
    unsafe {
        SetWindowTextW(control(parent, id), text.as_ptr());
    }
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
            scale(rect[0], dpi(parent)),
            scale(rect[1], dpi(parent)),
            scale(rect[2], dpi(parent)),
            scale(rect[3], dpi(parent)),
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
fn update_fields(parent: HWND, clear: bool) {
    let Some(i) = selection(parent) else { return };
    for n in 0..5 {
        let field = OPERATIONS[i].fields.get(n);
        set_text(
            parent,
            LABEL + n as i32,
            field.map(|f| f.label(language())).unwrap_or(""),
        );
        if clear {
            set_text(parent, FIELD + n as i32, "");
        }
        let show = if field.is_some() { SW_SHOW } else { SW_HIDE };
        let browse = if field.is_some_and(|f| f.kind != FieldKind::Text) {
            SW_SHOW
        } else {
            SW_HIDE
        };
        // SAFETY: controls belong to UI thread.
        unsafe {
            ShowWindow(control(parent, LABEL + n as i32), show);
            ShowWindow(control(parent, FIELD + n as i32), show);
            ShowWindow(control(parent, BROWSE + n as i32), browse);
        }
    }
}
fn refresh_language(parent: HWND) -> bool {
    let index = selection(parent).unwrap_or(0);
    let combo = control(parent, SELECT);
    // SAFETY: list items are copied synchronously.
    unsafe {
        SendMessageW(combo, CB_RESETCONTENT, 0, 0);
    }
    for op in OPERATIONS {
        let title = wide(op.title(language()));
        if unsafe { SendMessageW(combo, CB_ADDSTRING, 0, title.as_ptr() as LPARAM) } < 0 {
            return false;
        }
    }
    unsafe {
        SendMessageW(combo, CB_SETCURSEL, index, 0);
    }
    set_text(
        parent,
        HEADER,
        tr("VBA Builder — Windows x64", "VBA Builder — Windows x64"),
    );
    set_text(
        parent,
        HELP,
        tr(
            "Local files only · No macro execution · New outputs only",
            "Локальные файлы · Без запуска VBA · Только новые выходные файлы",
        ),
    );
    set_text(parent, RUN, tr("Run operation", "Выполнить"));
    for n in 0..5 {
        set_text(parent, BROWSE + n, tr("Browse…", "Обзор…"));
    }
    update_fields(parent, false);
    true
}
fn browse(parent: HWND, index: usize) {
    if WORK.with(|w| w.borrow().is_some()) {
        return;
    }
    let Some(op) = selection(parent) else { return };
    let Some(field) = OPERATIONS[op].fields.get(index) else {
        return;
    };
    match crate::dialogs::choose(parent, field.kind, language()) {
        Ok(Some(path)) => set_os_text(parent, FIELD + index as i32, path.as_os_str()),
        Ok(None) => {} // Cancel preserves the previous field.
        Err(e) => set_text(parent, LOG, &e),
    }
}

fn placement(parent: HWND, id: i32, rect: [i32; 4], d: u32) {
    let w = control(parent, id);
    if !w.is_null() {
        // SAFETY: controls belong to the UI thread.
        unsafe {
            MoveWindow(
                w,
                scale(rect[0], d),
                scale(rect[1], d),
                scale(rect[2], d),
                scale(rect[3], d),
                1,
            );
        }
    }
}
fn layout(parent: HWND) {
    let d = dpi(parent);
    let mut r: RECT = unsafe { std::mem::zeroed() };
    // SAFETY: writable RECT local to the GUI thread.
    if unsafe { GetClientRect(parent, &mut r) } == 0 {
        return;
    }
    let w = ((r.right as i64 * 96) / i64::from(d)) as i32;
    let h = ((r.bottom as i64 * 96) / i64::from(d)) as i32;
    let w = w.max(440);
    placement(parent, HEADER, [20, 14, w - 150, 24], d);
    placement(parent, LANGUAGE, [w - 120, 12, 100, 160], d);
    placement(parent, HELP, [20, 44, w - 40, 25], d);
    placement(parent, SELECT, [20, 78, w - 40, 420], d);
    for i in 0..5 {
        let y = 120 + i * 38;
        placement(parent, LABEL + i, [20, y + 4, 200, 26], d);
        placement(parent, FIELD + i, [223, y, w - 333, 28], d);
        placement(parent, BROWSE + i, [w - 106, y, 86, 28], d);
    }
    placement(parent, RUN, [20, 322, 170, 34], d);
    placement(parent, LOG, [20, 370, w - 40, (h - 390).max(85)], d);
}
fn update_font(parent: HWND) {
    let face = wide("Segoe UI");
    // SAFETY: create and own a GDI font for current DPI; assign it to
    // existing controls before replacing and deleting the previous font.
    unsafe {
        let font = CreateFontW(
            -scale(12, dpi(parent)),
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            0,
            0,
            face.as_ptr(),
        );
        if font.is_null() {
            return;
        }
        for id in [HEADER, HELP, LANGUAGE, SELECT, RUN, LOG]
            .into_iter()
            .chain(LABEL..LABEL + 5)
            .chain(FIELD..FIELD + 5)
            .chain(BROWSE..BROWSE + 5)
        {
            let h = control(parent, id);
            if !h.is_null() {
                SendMessageW(h, WM_SETFONT, font as usize, 1);
            }
        }
        let old = FONT.with(|slot| slot.replace(font));
        if !old.is_null() {
            DeleteObject(old);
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
            LANGUAGE,
            BROWSE,
            BROWSE + 1,
            BROWSE + 2,
            BROWSE + 3,
            BROWSE + 4,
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
            set_text(
                parent,
                LOG,
                if language() == Language::Russian {
                    "Заполните все обязательные поля."
                } else {
                    e
                },
            );
            return;
        }
    };
    let cli = match std::env::current_exe()
        .ok()
        .and_then(|gui| operations::sibling_cli(&gui).ok())
    {
        Some(p) if p.is_file() => p,
        _ => {
            set_text(
                parent,
                LOG,
                tr(
                    "vba-builder.exe must be next to this GUI.",
                    "vba-builder.exe должен находиться рядом с GUI.",
                ),
            );
            return;
        }
    };
    LAST_RESULT.with(|s| s.set(None));
    let (tx, rx) = mpsc::channel();
    // SAFETY: timer belongs to parent, no callback pointer or external data.
    if unsafe { SetTimer(parent, TIMER, 100, None) } == 0 {
        set_text(
            parent,
            LOG,
            tr("Unable to start UI timer.", "Не удалось запустить таймер."),
        );
        return;
    }
    WORK.with(|w| *w.borrow_mut() = Some(rx));
    busy(parent, true);
    set_text(
        parent,
        LOG,
        tr(
            "Running local structural operation...",
            "Выполняется локальная операция…",
        ),
    );
    let lang = language();
    let launched = std::thread::Builder::new().spawn(move || {
        let result = Command::new(cli)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let ok = result.as_ref().is_ok_and(|out| out.status.success());
        let log = match result {
            Ok(out) => {
                let mut log = format!(
                    "{}: {}\r\n\r\n",
                    lang.text("Exit status", "Код завершения"),
                    out.status
                );
                for bytes in [&out.stdout, &out.stderr] {
                    let end = bytes.len().min(120_000);
                    log.push_str(
                        &String::from_utf8_lossy(&bytes[..end])
                            .replace("\r\n", "\n")
                            .replace('\n', "\r\n"),
                    );
                    if end < bytes.len() {
                        log.push_str(
                            lang.text("\r\n[Display truncated]\r\n", "\r\n[Журнал сокращён]\r\n"),
                        );
                    }
                }
                log
            }
            Err(e) => format!(
                "{}: {e}",
                lang.text("Unable to start CLI", "Не удалось запустить CLI")
            ),
        };
        let _ = tx.send(RunResult { ok, log });
    });
    if let Err(e) = launched {
        WORK.with(|w| *w.borrow_mut() = None);
        // SAFETY: timer created above on this window.
        unsafe {
            KillTimer(parent, TIMER);
        }
        busy(parent, false);
        set_text(
            parent,
            LOG,
            &format!(
                "{}: {e}",
                tr(
                    "Unable to start worker",
                    "Не удалось запустить рабочий поток"
                )
            ),
        );
    }
}
fn poll(parent: HWND) {
    let result = WORK.with(|w| {
        let mut slot = w.borrow_mut();
        let r = match slot.as_ref()?.try_recv() {
            Ok(s) => s,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => RunResult {
                ok: false,
                log: tr("Worker disconnected.", "Рабочий поток отключён.").into(),
            },
        };
        *slot = None;
        Some(r)
    });
    if let Some(result) = result {
        LAST_RESULT.with(|s| s.set(Some(result.ok)));
        // SAFETY: timer created by start on this window.
        unsafe {
            KillTimer(parent, TIMER);
        }
        busy(parent, false);
        set_text(parent, LOG, &result.log);
    }
}
fn init(parent: HWND) -> bool {
    let header = child(parent, "STATIC", "", 0, [20, 14, 500, 24], HEADER);
    let help = child(parent, "STATIC", "", 0, [20, 44, 700, 25], HELP);
    let langs = child(
        parent,
        "COMBOBOX",
        "",
        WS_TABSTOP | CBS_DROPDOWNLIST as u32,
        [620, 12, 100, 160],
        LANGUAGE,
    );
    let combo = child(
        parent,
        "COMBOBOX",
        "",
        WS_TABSTOP | CBS_DROPDOWNLIST as u32 | WS_VSCROLL,
        [20, 78, 700, 420],
        SELECT,
    );
    if [header, help, langs, combo].iter().any(|w| w.is_null()) {
        return false;
    }
    for title in ["English", "Русский"] {
        let title = wide(title);
        // SAFETY: synchronous list item copy.
        if unsafe { SendMessageW(langs, CB_ADDSTRING, 0, title.as_ptr() as LPARAM) } < 0 {
            return false;
        }
    }
    unsafe {
        SendMessageW(
            langs,
            CB_SETCURSEL,
            usize::from(language() == Language::Russian),
            0,
        );
    }
    for i in 0..5 {
        let y = 120 + i * 38;
        let label = child(parent, "STATIC", "", 0, [20, y + 4, 200, 26], LABEL + i);
        let field = child(
            parent,
            "EDIT",
            "",
            WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
            [223, y, 407, 28],
            FIELD + i,
        );
        let browse = child(
            parent,
            "BUTTON",
            "",
            WS_TABSTOP,
            [634, y, 86, 28],
            BROWSE + i,
        );
        if label.is_null() || field.is_null() || browse.is_null() {
            return false;
        }
    }
    let button = child(parent, "BUTTON", "", WS_TABSTOP, [20, 322, 170, 34], RUN);
    let output = child(
        parent,
        "EDIT",
        tr(
            "Select an operation and local files.",
            "Выберите операцию и локальные файлы.",
        ),
        WS_BORDER | WS_VSCROLL | WS_TABSTOP | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32,
        [20, 370, 700, 210],
        LOG,
    );
    if button.is_null() || output.is_null() {
        return false;
    }
    if !refresh_language(parent) {
        return false;
    }
    update_font(parent);
    layout(parent);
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
                update_fields(parent, true);
            }
            if id == LANGUAGE && notification == CBN_SELCHANGE {
                // SAFETY: native combo-box, integer return.
                let ru =
                    unsafe { SendMessageW(control(parent, LANGUAGE), CB_GETCURSEL, 0, 0) } == 1;
                LANG.with(|l| {
                    l.set(if ru {
                        Language::Russian
                    } else {
                        Language::English
                    })
                });
                if !refresh_language(parent) {
                    set_text(
                        parent,
                        LOG,
                        tr("Language update failed.", "Не удалось обновить язык."),
                    );
                }
            }
            if (BROWSE..BROWSE + 5).contains(&id) && notification == BN_CLICKED {
                browse(parent, (id - BROWSE) as usize);
            }
            if id == RUN && notification == BN_CLICKED {
                start(parent);
            }
            0
        }
        WM_SIZE => {
            if !control(parent, LOG).is_null() {
                layout(parent);
            }
            0
        }
        WM_GETMINMAXINFO => {
            // SAFETY: Win32 supplies a writable MINMAXINFO in lparam.
            if lp != 0 {
                unsafe {
                    let p = &mut *(lp as *mut MINMAXINFO);
                    p.ptMinTrackSize.x = scale(625, dpi(parent));
                    p.ptMinTrackSize.y = scale(555, dpi(parent));
                }
            }
            0
        }
        WM_DPICHANGED => {
            // SAFETY: Win32 supplies a valid suggested RECT for the duration of this message.
            if lp != 0 {
                unsafe {
                    let r = *(lp as *const RECT);
                    SetWindowPos(
                        parent,
                        null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                update_font(parent);
                layout(parent);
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

pub fn run(smoke: bool, requested: Option<Language>, manifest: Option<&OsStr>) -> bool {
    // SAFETY: set DPI awareness before creating any HWND and read OS UI language.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let lang = requested.unwrap_or_else(|| {
        let id = unsafe { GetUserDefaultUILanguage() } & 0x3ff;
        if matches!(id, 0x19 | 0x23) {
            Language::Russian
        } else {
            Language::English
        }
    });
    LANG.with(|l| l.set(lang));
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
            hIcon: LoadIconW(instance, std::ptr::without_provenance(1)),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_WINDOW as usize + 1) as _,
            lpszMenuName: null(),
            lpszClassName: name.as_ptr(),
        };
        if RegisterClassW(&class) == 0 {
            return false;
        }
        let d = GetDpiForSystem().max(96);
        let mut bounds = RECT {
            left: 0,
            top: 0,
            right: scale(CLIENT_W, d),
            bottom: scale(CLIENT_H, d),
        };
        AdjustWindowRectExForDpi(&mut bounds, WINDOW_STYLE, 0, 0, d);
        let window = CreateWindowExW(
            0,
            name.as_ptr(),
            title.as_ptr(),
            WINDOW_STYLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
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
            let mut ok = (!cfg!(target_env = "msvc")
                || !LoadIconW(instance, std::ptr::without_provenance(1)).is_null())
                && !control(window, SELECT).is_null()
                && !control(window, RUN).is_null()
                && !control(window, LOG).is_null()
                && selection(window) == Some(0);
            // Exercise both languages and all operation field configurations,
            // without opening a chooser or writing a file.
            for lang in [Language::English, Language::Russian] {
                SendMessageW(control(window, SELECT), CB_SETCURSEL, 0, 0);
                update_fields(window, true);
                set_text(window, FIELD, "C:\\Test data\\Проверка.swp");
                LANG.with(|l| l.set(lang));
                ok &= refresh_language(window);
                ok &= read_field(window, FIELD) == "C:\\Test data\\Проверка.swp";
                ok &= read_field(window, LABEL) == OPERATIONS[0].fields[0].label(lang);
                for i in 0..OPERATIONS.len() {
                    SendMessageW(control(window, SELECT), CB_SETCURSEL, i, 0);
                    update_fields(window, true);
                    ok &= selection(window) == Some(i) && !control(window, BROWSE).is_null();
                }
            }
            if let Some(manifest) = manifest {
                if let Some(i) = OPERATIONS.iter().position(|op| op.verb == "verify-build") {
                    SendMessageW(control(window, SELECT), CB_SETCURSEL, i, 0);
                    update_fields(window, true);
                    set_os_text(window, FIELD, manifest);
                    set_text(window, FIELD + 1, "swp");
                    start(window);
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
                    while WORK.with(|w| w.borrow().is_some())
                        && std::time::Instant::now() < deadline
                    {
                        poll(window);
                        std::thread::sleep(std::time::Duration::from_millis(25));
                    }
                    ok &= LAST_RESULT.with(Cell::get) == Some(true);
                } else {
                    ok = false;
                }
            }
            KillTimer(window, TIMER);
            DestroyWindow(window);
            let font = FONT.with(|f| f.replace(null_mut()));
            if !font.is_null() {
                DeleteObject(font);
            }
            return ok;
        }
        ShowWindow(window, SW_SHOW);
        let mut msg: MSG = std::mem::zeroed();
        loop {
            let result = GetMessageW(&mut msg, null_mut(), 0, 0);
            if result <= 0 {
                let font = FONT.with(|f| f.replace(null_mut()));
                if !font.is_null() {
                    DeleteObject(font);
                }
                return result == 0;
            }
            if IsDialogMessageW(window, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
