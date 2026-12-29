//! Names and paths as UTF-16, the form in which the tree stores them on every system.

use std::ffi::{OsStr, OsString};

#[cfg(windows)]
mod system {
    use super::*;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    pub(crate) const SEPARATOR: u16 = b'\\' as u16;

    pub(crate) fn to_units(text: &OsStr) -> Vec<u16> {
        text.encode_wide().collect()
    }

    pub(crate) fn from_units(units: &[u16]) -> OsString {
        OsString::from_wide(units)
    }
}

#[cfg(not(windows))]
mod system {
    use super::*;

    pub(crate) const SEPARATOR: u16 = b'/' as u16;

    /// Phones only allow names in valid Unicode. Anything else gets a replacement character and
    /// so names no existing file, which means that it can be seen but not deleted.
    pub(crate) fn to_units(text: &OsStr) -> Vec<u16> {
        text.to_string_lossy().encode_utf16().collect()
    }

    pub(crate) fn from_units(units: &[u16]) -> OsString {
        String::from_utf16_lossy(units).into()
    }
}

pub(crate) use system::{SEPARATOR, from_units, to_units};
