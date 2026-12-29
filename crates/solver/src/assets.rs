//! Where the files that come with GTOpen are.
//!
//! In a checkout everything is in one folder, the working directory: the
//! page, the shipped nets, and what the user saves. An installed GTOpen (the
//! macOS app, the Windows setup) keeps them apart. Its launcher
//! (`crates/launcher`) starts the server in the user's own data folder and
//! names the program's read-only files in `GTOPEN_ASSETS`. That variable is
//! the one signal for "this is an installed GTOpen"; nothing is guessed from
//! where the program happens to be.
//!
//! So a file that ships with GTOpen is READ through [`shipped`], and
//! everything GTOpen WRITES keeps its plain relative path (`saves/...`,
//! `cache/...`), which is the user's folder in both cases.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The variable an installed GTOpen's launcher sets.
pub const ASSETS_VAR: &str = "GTOPEN_ASSETS";

/// The installed program's read-only files; `None` in a checkout.
pub fn package_dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        std::env::var_os(ASSETS_VAR)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    })
    .as_deref()
}

/// Where to read a file or folder that ships with GTOpen, by its path in the
/// repository. In a checkout that is the path itself.
pub fn shipped(rel: &str) -> PathBuf {
    under(package_dir(), rel)
}

/// The package's copy where it has one, so an update always brings its own
/// files; else the plain path (a table this computer worked out itself).
fn under(package: Option<&Path>, rel: &str) -> PathBuf {
    match package.map(|dir| dir.join(rel)) {
        Some(path) if path.exists() => path,
        _ => PathBuf::from(rel),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checkout_reads_the_plain_path() {
        assert_eq!(
            under(None, "cache/leaf_net_v1.bin"),
            Path::new("cache/leaf_net_v1.bin")
        );
    }

    #[test]
    fn a_package_reads_its_own_file_and_falls_back_to_the_data_folder() {
        let dir = std::env::temp_dir().join(format!("gtopen-assets-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("cache")).unwrap();
        std::fs::write(dir.join("cache/net.bin"), "x").unwrap();
        assert_eq!(
            under(Some(&dir), "cache/net.bin"),
            dir.join("cache/net.bin")
        );
        assert_eq!(
            under(Some(&dir), "cache/made_here.bin"),
            Path::new("cache/made_here.bin")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
