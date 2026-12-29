//! Groups files by extension.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FileType {
    Video,
    Image,
    Game,
    Code,
    Document,
    Audio,
    Archive,
    Other,
}

/// Longest extension we know, in bytes.
const MAX_EXTENSION: usize = 6;

impl FileType {
    pub const COUNT: usize = 8;
    pub const ALL: [FileType; Self::COUNT] = [
        FileType::Video,
        FileType::Image,
        FileType::Game,
        FileType::Code,
        FileType::Document,
        FileType::Audio,
        FileType::Archive,
        FileType::Other,
    ];

    /// Classifies a UTF-16 file name. Runs once per scanned file, so it does not allocate.
    pub fn from_name(name: &[u16]) -> FileType {
        let Some(dot) = name.iter().rposition(|&c| c == u16::from(b'.')) else {
            return FileType::Other;
        };
        let extension = &name[dot + 1..];
        // A leading dot marks a dotfile such as `.gitignore`, not an extension.
        if dot == 0 || extension.len() > MAX_EXTENSION {
            return FileType::Other;
        }
        let mut lower = [0u8; MAX_EXTENSION];
        for (out, &c) in lower.iter_mut().zip(extension) {
            match u8::try_from(c) {
                Ok(byte) => *out = byte.to_ascii_lowercase(),
                Err(_) => return FileType::Other,
            }
        }
        match &lower[..extension.len()] {
            b"mp4" | b"mkv" | b"mov" | b"avi" | b"wmv" | b"webm" | b"m4v" | b"mpg" | b"mpeg"
            | b"m2ts" => FileType::Video,
            b"jpg" | b"jpeg" | b"png" | b"gif" | b"webp" | b"bmp" | b"tif" | b"tiff" | b"heic"
            | b"avif" | b"svg" | b"ico" | b"psd" | b"raw" | b"cr2" | b"cr3" | b"nef" | b"arw"
            | b"dng" => FileType::Image,
            b"pak" | b"vpk" | b"bsa" | b"ba2" | b"wad" | b"uasset" | b"ucas" | b"utoc" | b"rpf"
            | b"forge" | b"assets" | b"bundle" => FileType::Game,
            b"exe" | b"dll" | b"msi" | b"lib" | b"obj" | b"pdb" | b"rlib" | b"rs" | b"c" | b"h"
            | b"cpp" | b"hpp" | b"cs" | b"java" | b"class" | b"jar" | b"js" | b"mjs" | b"jsx"
            | b"ts" | b"tsx" | b"py" | b"pyc" | b"go" | b"rb" | b"php" | b"html" | b"css"
            | b"json" | b"xml" | b"yaml" | b"yml" | b"toml" | b"sql" | b"sh" | b"ps1" | b"bat"
            | b"wasm" => FileType::Code,
            b"pdf" | b"doc" | b"docx" | b"xls" | b"xlsx" | b"ppt" | b"pptx" | b"odt" | b"ods"
            | b"odp" | b"txt" | b"md" | b"rtf" | b"epub" | b"csv" => FileType::Document,
            b"mp3" | b"flac" | b"wav" | b"ogg" | b"opus" | b"m4a" | b"aac" | b"wma" | b"aiff"
            | b"mid" => FileType::Audio,
            b"zip" | b"7z" | b"rar" | b"tar" | b"gz" | b"xz" | b"bz2" | b"zst" | b"cab"
            | b"iso" | b"img" | b"vhd" | b"vhdx" => FileType::Archive,
            _ => FileType::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::FileType::{self, *};

    fn t(s: &str) -> FileType {
        FileType::from_name(&s.encode_utf16().collect::<Vec<_>>())
    }

    #[test]
    fn known_extensions() {
        for (name, want) in [
            ("a.mp4", Video),
            ("a.jpg", Image),
            ("a.pak", Game),
            ("a.exe", Code),
            ("a.dll", Code),
            ("a.rs", Code),
            ("a.pdf", Document),
            ("a.flac", Audio),
            ("a.zip", Archive),
            ("a.sys", Other),
        ] {
            assert_eq!(t(name), want, "{name}");
        }
    }

    #[test]
    fn case_is_ignored() {
        assert_eq!(t("FILM.MKV"), Video);
    }

    #[test]
    fn only_last_extension_counts() {
        assert_eq!(t("photo.jpg.zip"), Archive);
    }

    #[test]
    fn without_extension_is_other() {
        for n in ["README", ".mp4", "name.", "", "a.sehrlangeendung"] {
            assert_eq!(t(n), Other, "{n}");
        }
    }

    #[test]
    fn invalid_unicode_is_other() {
        assert_eq!(FileType::from_name(&[0xD800, 0x2E, 0xD800]), Other);
    }
}
