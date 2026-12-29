//! Native filename and directory selection. Dialogs choose paths only;
//! the CLI remains responsible for creating new outputs exclusively.
use crate::operations::{FieldKind, Language, next_output_folder};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
    UI::{
        Controls::Dialogs::*,
        Shell::{
            BIF_EDITBOX, BIF_NEWDIALOGSTYLE, BIF_NONEWFOLDERBUTTON, BIF_RETURNONLYFSDIRS,
            BROWSEINFOW, GPFIDL_DEFAULT, SHBrowseForFolderW, SHGetPathFromIDListEx,
        },
    },
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn path(buffer: &[u16]) -> Option<PathBuf> {
    let end = buffer.iter().position(|&x| x == 0)?;
    (end > 0).then(|| PathBuf::from(OsString::from_wide(&buffer[..end])))
}
// Only known allowlisted extension strings are used in filters.
fn filter(ext: &str, lang: Language) -> Vec<u16> {
    let pattern = if ext.is_empty() {
        "*.*".into()
    } else {
        ext.split(';')
            .map(|s| format!("*.{s}"))
            .collect::<Vec<_>>()
            .join(";")
    };
    let label = lang.text("Supported files", "Поддерживаемые файлы");
    let all = lang.text("All files", "Все файлы");
    format!("{label} ({pattern})\0{pattern}\0{all} (*.*)\0*.*\0\0")
        .encode_utf16()
        .collect()
}
fn file(parent: HWND, ext: &str, save: bool, lang: Language) -> Result<Option<PathBuf>, String> {
    let mut buffer = vec![0u16; 32768];
    let filters = filter(ext, lang);
    let default_ext = wide(ext);
    let title = wide(if save {
        lang.text("Choose a NEW output file", "Выберите НОВЫЙ выходной файл")
    } else {
        lang.text("Choose existing file", "Выберите существующий файл")
    });
    // SAFETY: all embedded pointers reference buffers live until the modal
    // synchronous call returns. No hook or buffer escapes the GUI thread.
    unsafe {
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = parent;
        ofn.lpstrFilter = filters.as_ptr();
        ofn.nFilterIndex = 1;
        ofn.lpstrFile = buffer.as_mut_ptr();
        ofn.nMaxFile = buffer.len() as u32;
        ofn.lpstrTitle = title.as_ptr();
        ofn.lpstrDefExt = if save && !ext.is_empty() {
            default_ext.as_ptr()
        } else {
            null()
        };
        ofn.Flags = OFN_EXPLORER
            | OFN_ENABLESIZING
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NODEREFERENCELINKS
            | if save {
                OFN_NOTESTFILECREATE
            } else {
                OFN_FILEMUSTEXIST
            };
        let result = if save {
            GetSaveFileNameW(&mut ofn)
        } else {
            GetOpenFileNameW(&mut ofn)
        };
        if result == 0 {
            let error = CommDlgExtendedError();
            return if error == 0 {
                Ok(None)
            } else {
                Err(format!(
                    "{}: {error:#x}",
                    lang.text("File dialog error", "Ошибка диалога файла")
                ))
            };
        }
    }
    let Some(p) = path(&buffer) else {
        return Ok(None);
    };
    if save {
        match std::fs::symlink_metadata(&p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Ok(_) => {
                return Err(lang
                    .text(
                        "Output already exists. Choose a new name.",
                        "Выходной файл уже существует. Выберите новое имя.",
                    )
                    .into());
            }
            Err(e) => {
                return Err(format!(
                    "{}: {e}",
                    lang.text("Cannot check output", "Не удалось проверить выходной файл")
                ));
            }
        }
    }
    Ok(Some(p))
}
fn directory(parent: HWND, title: &str, lang: Language) -> Result<Option<PathBuf>, String> {
    let title = wide(title);
    let mut display = vec![0u16; 260];
    let mut buffer = vec![0u16; 32768];
    // SAFETY: initialize STA on the UI thread, balance every successful call;
    // shell PIDL is freed with CoTaskMemFree after path conversion.
    unsafe {
        if CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) < 0 {
            return Err(lang
                .text(
                    "Folder dialog could not initialize COM.",
                    "Не удалось открыть диалог папок (COM).",
                )
                .into());
        }
        let info = BROWSEINFOW {
            hwndOwner: parent,
            pidlRoot: null_mut(),
            pszDisplayName: display.as_mut_ptr(),
            lpszTitle: title.as_ptr(),
            ulFlags: BIF_RETURNONLYFSDIRS
                | BIF_NEWDIALOGSTYLE
                | BIF_NONEWFOLDERBUTTON
                | BIF_EDITBOX,
            lpfn: None,
            lParam: 0,
            iImage: 0,
        };
        let pidl = SHBrowseForFolderW(&info);
        let result = if pidl.is_null() {
            Ok(None)
        } else {
            let ok = SHGetPathFromIDListEx(
                pidl,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                GPFIDL_DEFAULT,
            );
            CoTaskMemFree(pidl.cast());
            if ok == 0 {
                Err(lang
                    .text(
                        "Select a filesystem folder.",
                        "Выберите папку файловой системы.",
                    )
                    .into())
            } else {
                Ok(path(&buffer))
            }
        };
        CoUninitialize();
        result
    }
}

pub fn choose(parent: HWND, kind: FieldKind, lang: Language) -> Result<Option<PathBuf>, String> {
    match kind {
        FieldKind::OpenFile(ext) => file(parent, ext, false, lang),
        FieldKind::SaveFile(ext) => file(parent, ext, true, lang),
        FieldKind::OpenDirectory => directory(
            parent,
            lang.text("Choose existing folder", "Выберите существующую папку"),
            lang,
        ),
        FieldKind::NewDirectory(leaf) => {
            let Some(parent) = directory(
                parent,
                lang.text(
                    "Choose parent folder; a NEW child path will be suggested",
                    "Выберите родительскую папку; будет предложен НОВЫЙ путь",
                ),
                lang,
            )?
            else {
                return Ok(None);
            };
            next_output_folder(Path::new(&parent), leaf)
                .map(Some)
                .ok_or_else(|| {
                    lang.text(
                        "Cannot find unused child folder name.",
                        "Не удалось подобрать свободное имя папки.",
                    )
                    .into()
                })
        }
        FieldKind::Text => Ok(None),
    }
}
