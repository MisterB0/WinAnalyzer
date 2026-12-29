//! The only module that talks to the Windows API, and the only one with `unsafe` code.

use std::ffi::c_void;
use std::io;
use std::mem::{offset_of, size_of};
use std::os::windows::ffi::OsStrExt;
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

use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_OK, MessageBoxW, SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};

use crate::batch::{DirBatch, EntryKind, ReadStatus};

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
#[path = "../tests/common/mod.rs"]
mod common;

#[cfg(test)]
mod tests {
    use super::common::{Locked, junction, verbatim};
    use super::*;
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
    fn volume_used_is_plausible() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(volume_used(tmp.path()).unwrap() > 0);
        assert!(volume_used(&tmp.path().join("missing")).is_err());
    }
}
