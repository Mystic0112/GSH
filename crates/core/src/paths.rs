use std::path::{Path, PathBuf};

/// Usa a grafia DOS/UNC normal para identidade e exibição de caminhos.
pub fn without_verbatim_prefix(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        use std::ffi::OsString;
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        use std::path::{Component, Prefix};

        if let Some(Component::Prefix(prefix)) = path.components().next() {
            let (skip, prepend_unc) = match prefix.kind() {
                Prefix::VerbatimDisk(_) => (4, false),
                Prefix::VerbatimUNC(..) => (8, true),
                _ => return path.to_path_buf(),
            };
            let wide = path.as_os_str().encode_wide().collect::<Vec<_>>();
            if let Some(tail) = wide.get(skip..) {
                let mut normalized = Vec::new();
                if prepend_unc {
                    normalized.extend([u16::from(b'\\'); 2]);
                }
                normalized.extend_from_slice(tail);
                return PathBuf::from(OsString::from_wide(&normalized));
            }
        }
    }
    path.to_path_buf()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn normalizes_only_verbatim_drive_and_unc_paths() {
        for (input, expected) in [
            (r"\\?\C:\Users\Hélio\leia.md", r"C:\Users\Hélio\leia.md"),
            (r"\\?\UNC\host\share\leia.md", r"\\host\share\leia.md"),
            (r"\\host\share\leia.md", r"\\host\share\leia.md"),
            (r"\\?\Volume{abc}\leia.md", r"\\?\Volume{abc}\leia.md"),
        ] {
            assert_eq!(
                without_verbatim_prefix(Path::new(input)).as_os_str(),
                std::ffi::OsStr::new(expected)
            );
        }
    }
}
