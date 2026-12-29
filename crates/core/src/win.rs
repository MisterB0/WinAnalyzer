//! The only module that talks to the Windows API, and the only one with `unsafe` code.

use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::mem::{offset_of, size_of};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_INVALID_DATA,
    ERROR_NO_MORE_FILES, ERROR_PATH_NOT_FOUND, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_NO_RECALL, FILE_ID_BOTH_DIR_INFO,
    FILE_LIST_DIRECTORY, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FileIdBothDirectoryInfo, GetDiskFreeSpaceExW, GetFileInformationByHandleEx, GetLogicalDrives,
    GetVolumeInformationW, OPEN_EXISTING,
};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
use windows_sys::Win32::System::Registry::{HKEY_CLASSES_ROOT, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};
use windows_sys::Win32::UI::Shell::{
    AssocIsDangerous, FO_DELETE, FOF_ALLOWUNDO, FOF_NO_CONNECTED_ELEMENTS, FOF_NOCONFIRMATION,
    FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, FOLDERID_Desktop, FOLDERID_Documents,
    FOLDERID_Downloads, FOLDERID_Fonts, FOLDERID_LocalAppData, FOLDERID_LocalAppDataLow,
    FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_ProgramData,
    FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX64, FOLDERID_ProgramFilesX86, FOLDERID_Public,
    FOLDERID_RoamingAppData, FOLDERID_SavedGames, FOLDERID_SkyDrive, FOLDERID_UserProfiles,
    FOLDERID_Videos, FOLDERID_Windows, KF_FLAG_DONT_VERIFY, SHFILEOPSTRUCTW, SHFileOperationW,
    SHGetKnownFolderPath, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_OK, MessageBoxW, SPI_GETCLIENTAREAANIMATION, SW_SHOWNORMAL,
    SystemParametersInfoW,
};
use windows_sys::core::GUID;

use crate::batch::{DirBatch, EntryKind, ReadStatus};
use crate::guard::{Guard, Risk};

const BUFFER_BYTES: usize = 64 * 1024;

/// Set in reparse tags that stand for another path: symlinks, junctions, mount points.
/// Cloud folders such as OneDrive use tags without it and hold real entries.
const NAME_SURROGATE: u32 = 0x2000_0000;

/// Lists directories. Keeps its buffer between calls, so use one per thread.
pub(crate) struct DirReader {
    /// `u64` gives the 8-byte alignment that `FILE_ID_BOTH_DIR_INFO` requires.
    buffer: Vec<u64>,
}

impl DirReader {
    pub(crate) fn new() -> Self {
        DirReader {
            buffer: vec![0; BUFFER_BYTES / size_of::<u64>()],
        }
    }

    /// Appends the entries of `path` to `batch` and sets its status.
    /// `path` is a `\\?\` path without a terminating zero.
    pub(crate) fn read(&mut self, path: &[u16], batch: &mut DirBatch) {
        batch.status = match self.read_entries(path, batch) {
            Ok(()) => ReadStatus::Complete,
            Err(ERROR_ACCESS_DENIED) => ReadStatus::AccessDenied,
            Err(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) => ReadStatus::Vanished,
            Err(code) => ReadStatus::Failed(code),
        };
    }

    fn read_entries(&mut self, path: &[u16], batch: &mut DirBatch) -> Result<(), u32> {
        let dir = Handle::open_dir(path)?;
        let mut first = true;
        loop {
            // SAFETY: the handle is open and the buffer is writable for the length passed.
            let ok = unsafe {
                GetFileInformationByHandleEx(
                    dir.0,
                    FileIdBothDirectoryInfo,
                    self.buffer.as_mut_ptr().cast::<c_void>(),
                    BUFFER_BYTES as u32,
                )
            };
            if ok == 0 {
                return match last_error() {
                    ERROR_NO_MORE_FILES => Ok(()),
                    // Empty volume roots have no "." entry and report this instead.
                    ERROR_FILE_NOT_FOUND if first => Ok(()),
                    code => Err(code),
                };
            }
            first = false;
            self.parse(batch)?;
        }
    }

    /// Walks the chain of variable-length records Windows wrote into the buffer.
    fn parse(&self, batch: &mut DirBatch) -> Result<(), u32> {
        const NAME_OFFSET: usize = offset_of!(FILE_ID_BOTH_DIR_INFO, FileName);
        let mut offset = 0;
        loop {
            if offset % align_of::<FILE_ID_BOTH_DIR_INFO>() != 0
                || offset + size_of::<FILE_ID_BOTH_DIR_INFO>() > BUFFER_BYTES
            {
                return Err(ERROR_INVALID_DATA);
            }
            // SAFETY: the check above keeps the record aligned and inside the initialized
            // buffer, and the struct consists of integers, which are valid for any bits.
            let record = unsafe { self.buffer.as_ptr().cast::<u8>().add(offset) };
            let info = unsafe { &*record.cast::<FILE_ID_BOTH_DIR_INFO>() };

            let name_bytes = info.FileNameLength as usize;
            if offset + NAME_OFFSET + name_bytes > BUFFER_BYTES {
                return Err(ERROR_INVALID_DATA);
            }
            // SAFETY: the name lies inside the buffer (checked above), and its offset is even.
            // It is derived from `record` because it extends past the end of the struct.
            let name = unsafe {
                std::slice::from_raw_parts(record.add(NAME_OFFSET).cast::<u16>(), name_bytes / 2)
            };
            const DOT: u16 = b'.' as u16;
            if name != [DOT] && name != [DOT, DOT] {
                batch.push(
                    name,
                    kind(info),
                    info.EndOfFile.try_into().unwrap_or(0),
                    info.AllocationSize.try_into().unwrap_or(0),
                    unix_seconds(info.LastWriteTime),
                );
            }

            match info.NextEntryOffset as usize {
                0 => return Ok(()),
                next => offset += next,
            }
        }
    }
}

fn kind(info: &FILE_ID_BOTH_DIR_INFO) -> EntryKind {
    // For reparse points, Windows stores the reparse tag in `EaSize`.
    if info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 && info.EaSize & NAME_SURROGATE != 0
    {
        EntryKind::Link
    } else if info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
        EntryKind::Dir
    } else {
        EntryKind::File
    }
}

/// Converts a FILETIME (100 ns steps since 1601). Clamps to what a `u32` can hold.
fn unix_seconds(filetime: i64) -> u32 {
    const SECONDS_1601_TO_1970: i64 = 11_644_473_600;
    let seconds = filetime / 10_000_000 - SECONDS_1601_TO_1970;
    seconds.clamp(0, i64::from(u32::MAX)) as u32
}

/// Name and space of a drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// Name given by the user, often empty.
    pub label: String,
    pub total: u64,
    pub free: u64,
}

/// Roots of all drives, like `C:\`. Quick, because it does not touch the drives.
pub fn drives() -> Vec<PathBuf> {
    // SAFETY: has no preconditions.
    let present = unsafe { GetLogicalDrives() };
    (0..26)
        .filter(|i| present >> i & 1 == 1)
        .map(|i| PathBuf::from(format!("{}:\\", char::from(b'A' + i))))
        .collect()
}

/// `None` without a readable medium. May take many seconds if a network drive is unreachable.
pub fn read_drive(path: &Path) -> Option<Drive> {
    let mut old_mode = 0;
    // Without this, Windows asks for a disk when a card reader is empty.
    // SAFETY: the pointer refers to a live variable.
    unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, &mut old_mode) };
    let drive = query_drive(path);
    // SAFETY: restores the mode from above. The previous value is not needed.
    unsafe { SetThreadErrorMode(old_mode, ptr::null_mut()) };
    drive
}

fn query_drive(path: &Path) -> Option<Drive> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let (mut total, mut free) = (0, 0);
    // SAFETY: the path is zero-terminated and both pointers refer to live variables.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), ptr::null_mut(), &mut total, &mut free) };
    if ok == 0 || total == 0 {
        return None;
    }
    let mut label = [0u16; 261];
    // SAFETY: the path is zero-terminated, the buffer is as long as stated, and all other
    // results are optional.
    let ok = unsafe {
        GetVolumeInformationW(
            wide.as_ptr(),
            label.as_mut_ptr(),
            label.len() as u32,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
        )
    };
    let length = label.iter().position(|&c| c == 0).unwrap_or(0);
    Some(Drive {
        label: if ok == 0 {
            String::new()
        } else {
            String::from_utf16_lossy(&label[..length])
        },
        total,
        free,
    })
}

/// Whether Windows is displayed in German.
pub fn prefers_german() -> bool {
    const PRIMARY_LANGUAGE: u16 = 0x3ff;
    const GERMAN: u16 = 0x07;
    // SAFETY: has no preconditions.
    unsafe { GetUserDefaultUILanguage() & PRIMARY_LANGUAGE == GERMAN }
}

/// Used bytes of the volume that contains the directory `path`.
pub fn volume_used(path: &Path) -> io::Result<u64> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let (mut total, mut free) = (0, 0);
    // SAFETY: the path is zero-terminated and both pointers refer to live variables.
    let ok = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), ptr::null_mut(), &mut total, &mut free) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(total.saturating_sub(free))
}

/// Lets other threads go first when there is not enough computing time for all.
pub(crate) fn lower_thread_priority() {
    // Without success, the scan competes with the user interface, but still works.
    // SAFETY: the handle of the current thread is always valid.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

/// Whether the user wants animations ("Animation effects" in the Windows settings).
pub fn animations_enabled() -> bool {
    let mut enabled: i32 = 1;
    // SAFETY: for this action, Windows writes one BOOL to the pointer, which refers to a live i32.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&raw mut enabled).cast::<c_void>(),
            0,
        )
    };
    ok == 0 || enabled != 0
}

/// Why a folder is important.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Known {
    Windows,
    Programs,
    Cloud,
    /// Of the user or shared by all users.
    Personal,
}

/// Where the important folders of this computer are, even if the user has moved them.
pub(crate) fn known_folders() -> Vec<(Known, PathBuf)> {
    const FOLDERS: [(Known, GUID); 20] = [
        (Known::Windows, FOLDERID_Windows),
        (Known::Programs, FOLDERID_ProgramFiles),
        (Known::Programs, FOLDERID_ProgramFilesX64),
        (Known::Programs, FOLDERID_ProgramFilesX86),
        (Known::Cloud, FOLDERID_SkyDrive),
        (Known::Personal, FOLDERID_ProgramData),
        (Known::Personal, FOLDERID_UserProfiles),
        (Known::Personal, FOLDERID_Public),
        (Known::Personal, FOLDERID_Profile),
        (Known::Personal, FOLDERID_RoamingAppData),
        (Known::Personal, FOLDERID_LocalAppData),
        (Known::Personal, FOLDERID_LocalAppDataLow),
        (Known::Personal, FOLDERID_Desktop),
        (Known::Personal, FOLDERID_Documents),
        (Known::Personal, FOLDERID_Downloads),
        (Known::Personal, FOLDERID_Music),
        (Known::Personal, FOLDERID_Pictures),
        (Known::Personal, FOLDERID_Videos),
        (Known::Personal, FOLDERID_SavedGames),
        (Known::Personal, FOLDERID_Fonts),
    ];
    let mut folders: Vec<_> = FOLDERS
        .iter()
        .filter_map(|(known, id)| Some((*known, known_folder(id)?)))
        .collect();

    // The real one, even in a remote session that has a Windows folder of its own.
    let mut buffer = [0u16; 260];
    // SAFETY: the buffer is as long as stated.
    let length =
        unsafe { GetSystemWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if 0 < length && length < buffer.len() {
        let windows = PathBuf::from(OsString::from_wide(&buffer[..length]));
        folders.push((Known::Windows, windows));
    }
    let clouds = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"];
    let clouds = clouds.into_iter().filter_map(std::env::var_os);
    folders.extend(clouds.map(|p| (Known::Cloud, PathBuf::from(p))));
    folders
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    let mut text: *mut u16 = ptr::null_mut();
    // SAFETY: the id and the pointer for the result refer to live variables.
    let status =
        unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY as u32, ptr::null_mut(), &mut text) };
    let path = (status >= 0 && !text.is_null()).then(|| {
        // SAFETY: on success, Windows returns a zero-terminated text.
        let units = unsafe {
            let length = (0..).take_while(|&i| *text.add(i) != 0).count();
            std::slice::from_raw_parts(text, length)
        };
        PathBuf::from(OsString::from_wide(units))
    });
    // SAFETY: the text belongs to us, even after a failure. Null is allowed.
    unsafe { CoTaskMemFree(text.cast_const().cast()) };
    path
}

/// Whether Windows considers files of this type a danger, like programs and scripts.
pub fn is_dangerous(name: &str) -> bool {
    // Windows ignores dots and spaces at the end.
    let name = name.trim_end_matches(['.', ' ']);
    let Some((_, extension)) = name.rsplit_once('.') else {
        return false;
    };
    const MORE: [&str; 32] = [
        "exe",
        "com",
        "scr",
        "pif",
        "msi",
        "msp",
        "msu",
        "bat",
        "cmd",
        "ps1",
        "vbs",
        "vbe",
        "js",
        "jse",
        "wsf",
        "wsh",
        "wsc",
        "sct",
        "hta",
        "reg",
        "cpl",
        "jar",
        "lnk",
        "url",
        "msc",
        "chm",
        "scf",
        "xll",
        "py",
        "pyw",
        "diagcab",
        "settingcontent-ms",
    ];
    const PACKAGES: [&str; 7] = [
        "appx",
        "appxbundle",
        "msix",
        "msixbundle",
        "appinstaller",
        "application",
        "appref-ms",
    ];
    let is = |e: &&str| extension.eq_ignore_ascii_case(e);
    if MORE.iter().chain(&PACKAGES).any(is) {
        return true;
    }
    let text: Vec<u16> = format!(".{extension}").encode_utf16().chain([0]).collect();
    // SAFETY: the text is zero-terminated.
    unsafe { AssocIsDangerous(text.as_ptr()) != 0 }
}

/// What became of a request to delete something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deletion {
    /// Nothing is left at the path.
    Done,
    /// Something is still there: the user said no, a file is in use, or rights are missing.
    Incomplete,
    /// Not even tried, see [`crate::Risk::Protected`].
    Refused,
}

/// Moves a file or folder to the recycle bin, or deletes it for good.
///
/// Windows shows its own dialogs on top of `window` (0 for none): for progress, for
/// administrator rights, and if something does not fit into the recycle bin. Blocks meanwhile.
pub fn delete(path: &Path, permanently: bool, window: isize) -> Deletion {
    // An unplugged drive or a lost network is not the same as deleted.
    let is_gone = || {
        let error = path.symlink_metadata().err();
        error.is_some_and(|e| e.kind() == io::ErrorKind::NotFound)
            && path.parent().is_some_and(|p| p.symlink_metadata().is_ok())
    };
    if Guard::new().check(path) == Some(Risk::Protected) {
        return Deletion::Refused;
    }
    if is_gone() {
        return Deletion::Done;
    }
    if let Some(plain) = shell_path(path) {
        // Two zeros end the list of paths.
        let from: Vec<u16> = plain.into_iter().chain([0, 0]).collect();
        let mut flags = FOF_NOCONFIRMATION
            // Otherwise `page_files` would go along with `page.htm`.
            | FOF_NO_CONNECTED_ELEMENTS;
        if !permanently {
            // Ask before anything is deleted for good that was meant for the bin.
            flags |= FOF_ALLOWUNDO | FOF_WANTNUKEWARNING;
        }
        // Never suppress the question whether something may be deleted for good.
        if window == 0 && permanently {
            flags |= FOF_SILENT | FOF_NOERRORUI;
        }
        let mut operation = SHFILEOPSTRUCTW {
            hwnd: window as HWND,
            wFunc: FO_DELETE,
            pFrom: from.as_ptr(),
            fFlags: flags as u16,
            ..Default::default()
        };
        with_com(|| {
            // SAFETY: the structure is complete, and the list of paths ends with two zeros and
            // outlives the call.
            unsafe { SHFileOperationW(&mut operation) }
        });
    } else if permanently {
        // The shell cannot handle long paths and odd names. These functions can, and they
        // do not follow links either.
        let is_dir = path.symlink_metadata().is_ok_and(|m| m.is_dir());
        // What matters is what is left, see below.
        let _ = if is_dir {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path))
        };
    }
    if is_gone() {
        Deletion::Done
    } else {
        Deletion::Incomplete
    }
}

/// Opens a file or folder with the program that is responsible for it.
pub fn open_path(path: &Path) -> bool {
    let is_dir = path.symlink_metadata().is_ok_and(|m| m.is_dir());
    // Without an extension, Windows might start `setup.exe` instead of opening `setup`.
    if !is_dir && path.extension().is_none() {
        return false;
    }
    shell_path(path).is_some_and(|mut p| {
        // With the backslash, `tool` cannot be mistaken for a `tool.exe` next to it.
        if is_dir && p.last() != Some(&u16::from(b'\\')) {
            p.push(b'\\'.into());
        }
        open(&OsString::from_wide(&p))
    })
}

/// Opens a link with the program that is responsible for it.
pub fn open_link(link: &str) -> bool {
    open(OsStr::new(link))
}

fn open(target: &OsStr) -> bool {
    let target: Vec<u16> = target.encode_wide().chain([0]).collect();
    with_com(|| {
        // SAFETY: the text is zero-terminated and outlives the call, the rest is optional.
        let result = unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                ptr::null(),
                target.as_ptr(),
                ptr::null(),
                ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        // By definition, everything above 32 is a success.
        result as usize > 32
    })
}

/// Whether a program is registered for links that start with `scheme`.
pub fn opens_links(scheme: &str) -> bool {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, value) = (wide(scheme), wide("URL Protocol"));
    // SAFETY: both texts are zero-terminated, and all results are optional.
    let status = unsafe {
        RegGetValueW(
            HKEY_CLASSES_ROOT,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    status == 0
}

/// The path without `\\?\` if the shell can deal with it.
fn shell_path(path: &Path) -> Option<Vec<u16>> {
    const MAX_PATH: usize = 260;
    let text = path.to_str()?;
    let plain = if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{share}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(text).to_owned()
    };
    let is_odd = Path::new(&plain).components().any(|c| {
        let name = c.as_os_str().to_string_lossy().to_lowercase();
        let stem = name.split('.').next().unwrap_or_default().trim_end();
        // Dots and spaces at the end would be dropped, and another file would be meant. Some
        // names stand for devices.
        const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];
        // Like `com1`. There are even ports with superscript numbers.
        let port = stem
            .strip_prefix("com")
            .or_else(|| stem.strip_prefix("lpt"));
        let is_port = port.is_some_and(|n| {
            let mut n = n.chars();
            matches!(
                (n.next(), n.next()),
                (Some('0'..='9' | '¹' | '²' | '³'), None)
            )
        });
        name.ends_with(['.', ' ']) || DEVICES.contains(&stem) || is_port
    });
    let units: Vec<u16> = plain.encode_utf16().collect();
    (!is_odd && units.len() < MAX_PATH - 1).then_some(units)
}

/// The shell wants COM to be ready on the thread that calls it.
fn with_com<T>(work: impl FnOnce() -> T) -> T {
    // SAFETY: has no preconditions. If COM was ready in another way, that is fine as well.
    let ready = unsafe { CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) };
    let result = work();
    if ready >= 0 {
        // SAFETY: matches the successful call above.
        unsafe { CoUninitialize() };
    }
    result
}

/// Shows an error message and waits until it is closed. For programs without a console.
pub fn show_error(title: &str, message: &str) {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (title, message) = (wide(title), wide(message));
    // SAFETY: both texts are zero-terminated and outlive the call. No owner window is needed.
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        )
    };
}

fn last_error() -> u32 {
    // SAFETY: has no preconditions.
    unsafe { GetLastError() }
}

struct Handle(HANDLE);

impl Handle {
    fn open_dir(path: &[u16]) -> Result<Handle, u32> {
        let path: Vec<u16> = path.iter().copied().chain([0]).collect();
        // SAFETY: the path is zero-terminated and the optional pointers are null.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                FILE_LIST_DIRECTORY,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                ptr::null(),
                OPEN_EXISTING,
                // Backup semantics is required to open directories at all.
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_NO_RECALL,
                ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            Err(last_error())
        } else {
            Ok(Handle(handle))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateFileW and is closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{Locked, junction, verbatim};
    use std::collections::HashSet;
    use std::fs;
    use std::time::UNIX_EPOCH;

    fn read(dir: &Path) -> DirBatch {
        let path: Vec<u16> = verbatim(dir).as_os_str().encode_wide().collect();
        let mut batch = DirBatch::new();
        DirReader::new().read(&path, &mut batch);
        batch
    }

    fn names(batch: &DirBatch) -> Vec<String> {
        let mut names: Vec<_> = batch
            .iter()
            .map(|e| String::from_utf16(e.name).unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn reads_names_sizes_and_kinds() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("data.bin"), vec![1u8; 10_000]).unwrap();
        fs::create_dir(tmp.path().join("sub")).unwrap();
        let batch = read(tmp.path());
        assert_eq!(batch.status, ReadStatus::Complete);
        assert_eq!(names(&batch), ["data.bin", "sub"]);
        let file = batch.iter().find(|e| e.kind == EntryKind::File).unwrap();
        assert_eq!(file.logical, 10_000);
        assert!(file.allocated >= 10_000, "{}", file.allocated);
        assert!(batch.iter().any(|e| e.kind == EntryKind::Dir));
    }

    #[test]
    fn empty_directory_is_complete() {
        let tmp = tempfile::tempdir().unwrap();
        let batch = read(tmp.path());
        assert_eq!((batch.len(), batch.status), (0, ReadStatus::Complete));
    }

    #[test]
    fn more_entries_than_one_buffer() {
        let tmp = tempfile::tempdir().unwrap();
        for i in 0..3_000 {
            fs::write(tmp.path().join(format!("{i:060}")), []).unwrap();
        }
        let batch = read(tmp.path());
        assert_eq!(batch.status, ReadStatus::Complete);
        assert_eq!(batch.len(), 3_000);
        assert_eq!(
            names(&batch).into_iter().collect::<HashSet<_>>().len(),
            3_000
        );
    }

    #[test]
    fn junction_is_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        junction(&tmp.path().join("j"), target.path());
        let batch = read(tmp.path());
        assert_eq!(batch.iter().next().unwrap().kind, EntryKind::Link);
    }

    #[test]
    fn denied_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("locked");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("f"), []).unwrap();
        let _locked = Locked::new(&dir);
        let batch = read(&dir);
        assert_eq!((batch.len(), batch.status), (0, ReadStatus::AccessDenied));
    }

    #[test]
    fn missing_directory() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(read(&tmp.path().join("no")).status, ReadStatus::Vanished);
        assert_eq!(
            read(&tmp.path().join("no").join("no")).status,
            ReadStatus::Vanished
        );
    }

    #[test]
    fn trailing_dot_and_space() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["dot.", "space "] {
            let mut dir = verbatim(tmp.path()).into_os_string();
            dir.push(format!(r"\{name}"));
            fs::create_dir(&dir).unwrap();
            dir.push(r"\inner");
            fs::write(&dir, []).unwrap();
            assert_eq!(names(&read(&tmp.path().join(name))), ["inner"]);
        }
    }

    #[test]
    fn modified_time_matches_std() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("f");
        fs::write(&file, "x").unwrap();
        let expected = fs::metadata(&file).unwrap().modified().unwrap();
        let expected = expected.duration_since(UNIX_EPOCH).unwrap().as_secs();
        let actual = u64::from(read(tmp.path()).iter().next().unwrap().modified);
        assert!(actual.abs_diff(expected) <= 1, "{actual} != {expected}");
    }

    #[test]
    fn only_name_surrogates_are_links() {
        let kind_of = |attributes, tag| {
            kind(&FILE_ID_BOTH_DIR_INFO {
                FileAttributes: attributes,
                EaSize: tag,
                ..Default::default()
            })
        };
        const DIR: u32 = FILE_ATTRIBUTE_DIRECTORY;
        const REPARSE: u32 = FILE_ATTRIBUTE_REPARSE_POINT;
        assert_eq!(kind_of(DIR | REPARSE, 0xA000_0003), EntryKind::Link); // junction
        assert_eq!(kind_of(REPARSE, 0xA000_000C), EntryKind::Link); // file symlink
        assert_eq!(kind_of(DIR | REPARSE, 0x9000_001A), EntryKind::Dir); // OneDrive folder
        assert_eq!(kind_of(REPARSE, 0x9000_001A), EntryKind::File); // online-only file
        // Without the attribute, `EaSize` is a size and not a tag.
        assert_eq!(kind_of(DIR, 0xA000_0003), EntryKind::Dir);
    }

    #[test]
    fn filetime_before_1970_is_zero() {
        assert_eq!(unix_seconds(0), 0);
        assert_eq!(unix_seconds(116_444_736_010_000_000), 1);
        assert_eq!(unix_seconds(i64::MAX), u32::MAX);
    }

    #[test]
    fn system_drive_is_listed() {
        let system = std::env::var("SystemDrive").unwrap();
        let path = PathBuf::from(format!("{system}\\"));
        assert!(drives().contains(&path));
        let drive = read_drive(&path).unwrap();
        assert!(drive.total > drive.free && drive.free > 0);
        assert_eq!(read_drive(Path::new(r"C:\does\not\exist\")), None);
        prefers_german(); // must not crash, the answer depends on the computer
    }

    #[test]
    fn deletes_for_good_and_nothing_else() {
        let tmp = tempfile::tempdir().unwrap();
        let at = |name: &str| verbatim(tmp.path()).join(name);
        // Windows treats these two as one, unless told otherwise.
        fs::write(at("page.htm"), "x").unwrap();
        fs::create_dir(at("page_files")).unwrap();
        fs::write(at("page_files").join("keep"), "x").unwrap();
        assert_eq!(delete(&at("page.htm"), true, 0), Deletion::Done);
        assert!(at("page_files").join("keep").exists());

        // A link goes, its target stays.
        fs::create_dir(at("folder")).unwrap();
        junction(
            &tmp.path().join("folder").join("link"),
            &tmp.path().join("page_files"),
        );
        assert_eq!(delete(&at("folder"), true, 0), Deletion::Done);
        assert!(!at("folder").exists());
        assert!(at("page_files").join("keep").exists());

        assert_eq!(delete(&at("was never there"), true, 0), Deletion::Done);
        assert_eq!(tmp.path().read_dir().unwrap().count(), 1);
    }

    #[test]
    fn deletes_what_the_shell_cannot_handle() {
        let tmp = tempfile::tempdir().unwrap();
        let root = verbatim(tmp.path());
        fs::create_dir(root.join("dot")).unwrap();
        let odd = PathBuf::from(format!("{}\\dot.", root.display()));
        fs::create_dir(&odd).unwrap();
        // So are names of devices.
        fs::write(root.join("nul"), "x").unwrap();
        fs::write(root.join("com1.txt"), "x").unwrap();
        for name in ["nul", "com1.txt"] {
            assert_eq!(delete(&root.join(name), true, 0), Deletion::Done, "{name}");
        }
        // The bin does not work for such names. Then nothing may happen at all.
        assert_eq!(delete(&odd, false, 0), Deletion::Incomplete);
        assert_eq!(delete(&odd, true, 0), Deletion::Done);
        assert!(root.join("dot").exists());

        let long = root.join("a".repeat(200)).join("b".repeat(200));
        fs::create_dir_all(&long).unwrap();
        fs::write(long.join("f"), "x").unwrap();
        assert_eq!(delete(&long, true, 0), Deletion::Done);
    }

    #[test]
    fn only_real_device_names_are_special() {
        for path in [
            r"C:\x\comp\a.txt",
            r"C:\x\comm",
            r"C:\COMP.txt",
            r"C:\com",
            r"C:\com12",
        ] {
            assert!(shell_path(Path::new(path)).is_some(), "{path}");
        }
        for path in [
            r"C:\com1",
            r"C:\LPT9.txt",
            r"C:\nul\a",
            r"C:\COM¹",
            r"C:\con.tar.gz",
        ] {
            assert!(shell_path(Path::new(path)).is_none(), "{path}");
        }
    }

    #[test]
    fn files_in_use_are_reported() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("busy"), "x").unwrap();
        let _open = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(tmp.path().join("busy"))
            .unwrap();
        let path = verbatim(tmp.path()).join("busy");
        assert_eq!(delete(&path, true, 0), Deletion::Incomplete);
    }

    #[test]
    fn protected_folders_are_refused() {
        // An empty folder name of our own would do no harm, should this ever fail.
        let windows = std::env::var("SystemRoot").unwrap();
        let path = PathBuf::from(windows).join("winanalyzer-does-not-exist");
        assert_eq!(delete(&path, true, 0), Deletion::Refused);
    }

    /// Leaves a tiny file in the recycle bin, so it only runs on request.
    #[test]
    #[ignore = "uses the real recycle bin"]
    fn moves_to_the_recycle_bin() {
        let tmp = tempfile::tempdir().unwrap();
        let path = verbatim(tmp.path()).join("winanalyzer-test.txt");
        fs::write(&path, "x").unwrap();
        assert_eq!(delete(&path, false, 0), Deletion::Done);
    }

    #[test]
    fn link_types() {
        assert!(opens_links("https") && !opens_links("winanalyzer-does-not-exist"));
        assert!(!open_path(Path::new(r"C:\does\not\exist.winanalyzer")));
    }

    #[test]
    fn programs_are_dangerous() {
        for name in [
            "a.exe",
            "b.BAT",
            "photo.jpg.lnk",
            "x.exe. ",
            "s.msixbundle",
            "p.py",
        ] {
            assert!(is_dangerous(name), "{name}");
        }
        for name in ["a.txt", "exe", "film.mp4", "b.jpg", "c.zip"] {
            assert!(!is_dangerous(name), "{name}");
        }
    }

    #[test]
    fn volume_used_is_plausible() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(volume_used(tmp.path()).unwrap() > 0);
        assert!(volume_used(&tmp.path().join("missing")).is_err());
    }
}
