//! CurseForge addon-folder fingerprints, so addons installed by hand can be matched to
//! their exact CurseForge file via `POST /v1/fingerprints/{gameId}`.
//!
//! The file selection mirrors WowUp's `curse-folder-scanner.ts`, which reproduces what
//! CurseForge computes server side: start from the folder's `.toc` files (and a top-level
//! `Bindings.xml`), follow the `.lua`/`.xml` files they include and the `<Include>`/`<Script>`
//! files those XML files include, hash each with whitespace-normalized MurmurHash2, then
//! hash the sorted hashes joined as decimal strings.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

/// `.toc` suffixes CurseForge recognizes (`Foo_Forever.toc`, `Foo-Mainline.toc`, ...).
const TOC_FLAVORS: &[&str] = &[
    "mainline", "bcc", "tbc", "classic", "vanilla", "wrath", "wotlkc", "cata", "mists", "forever", "camelot",
];

static TOC_COMMENTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)\s*#.*$").unwrap());
static TOC_INCLUDE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*(.+\.(?:xml|lua))\s*$").unwrap());
static XML_COMMENTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").unwrap());
static XML_INCLUDE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?is)<(?:Include|Script)\s+file=["'](.+)["']\s*/>"#).unwrap());

/// MurmurHash2 (32-bit), as used by CurseForge.
fn murmur2(data: &[u8], seed: u32) -> u32 {
    const M: u32 = 0x5bd1_e995;
    let mut h = seed ^ data.len() as u32;
    let mut chunks = data.chunks_exact(4);
    for chunk in &mut chunks {
        let mut k = u32::from_le_bytes(chunk.try_into().unwrap());
        k = k.wrapping_mul(M);
        k ^= k >> 24;
        k = k.wrapping_mul(M);
        h = h.wrapping_mul(M) ^ k;
    }
    let tail = chunks.remainder();
    if !tail.is_empty() {
        for (i, b) in tail.iter().enumerate() {
            h ^= (*b as u32) << (8 * i);
        }
        h = h.wrapping_mul(M);
    }
    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^ (h >> 15)
}

/// CurseForge's file hash: MurmurHash2 with seed 1 over the bytes minus tab/LF/CR/space.
pub fn normalized_hash(data: &[u8]) -> u32 {
    let filtered: Vec<u8> = data.iter().copied().filter(|b| !matches!(b, 9 | 10 | 13 | 32)).collect();
    murmur2(&filtered, 1)
}

/// The scanner's regexes forbid any character preceded by `..`, which keeps includes from
/// escaping the addon folder. `prefix` is the part of the match the lookbehind applied to.
fn escapes_folder(prefix: &str) -> bool {
    prefix.as_bytes().windows(3).any(|w| &w[..2] == b"..")
}

fn has_invalid_path_chars(s: &str) -> bool {
    s.chars().any(|c| c == '|' || (c as u32) < 0x20)
}

fn is_fingerprint_toc(folder_lc: &str, file_lc: &str) -> bool {
    let Some(stem) = file_lc.strip_suffix(".toc").and_then(|s| s.strip_prefix(folder_lc)) else {
        return false;
    };
    stem.is_empty()
        || stem
            .strip_prefix(['-', '_', '|'])
            .is_some_and(|flavor| TOC_FLAVORS.contains(&flavor))
}

/// Resolves `.` and `..` without touching the filesystem, like Node's `path.join`.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn list_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            list_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

struct Scanner {
    /// Lowercased path → real path. Addon authors often get the case of includes wrong,
    /// which Windows forgives and Linux doesn't.
    files: HashMap<String, PathBuf>,
    matched: Vec<PathBuf>,
}

impl Scanner {
    fn process(&mut self, path: &Path) {
        let key = normalize(path).to_string_lossy().to_lowercase();
        let Some(real) = self.files.get(&key).cloned() else { return };
        if self.matched.contains(&real) {
            return;
        }
        self.matched.push(real.clone());

        // Extension checks are case-sensitive in the reference scanner.
        let ext = real.extension().and_then(|e| e.to_str()).unwrap_or_default();
        if ext != "toc" && ext != "xml" {
            return;
        }
        let Ok(bytes) = std::fs::read(&real) else { return };
        let text = String::from_utf8_lossy(&bytes);
        let (text, include_re, ext_len) = if ext == "toc" {
            (TOC_COMMENTS.replace_all(&text, ""), &*TOC_INCLUDE, 4)
        } else {
            (XML_COMMENTS.replace_all(&text, ""), &*XML_INCLUDE, 0)
        };

        let mut includes = Vec::new();
        for line in text.split('\n') {
            let Some(m) = include_re.captures(line.trim()).and_then(|c| c.get(1)) else { continue };
            let m = m.as_str();
            // For .toc the lookbehind covers everything but the trailing ".lua"/".xml".
            if escapes_folder(&m[..m.len() - ext_len]) {
                continue;
            }
            includes.push(m.trim().to_string());
        }

        let dir = real.parent().unwrap_or(Path::new("")).to_path_buf();
        for include in includes {
            if has_invalid_path_chars(&include) {
                break;
            }
            self.process(&dir.join(include.replace('\\', "/")));
        }
    }
}

/// Fingerprint of one addon folder, or `None` if it has no fingerprintable files.
pub fn folder_fingerprint(folder_path: &Path) -> Option<u32> {
    let folder_lc = folder_path.file_name()?.to_str()?.to_lowercase();
    let mut all = Vec::new();
    list_files(folder_path, &mut all);
    all.sort();

    let mut scanner = Scanner {
        // Keys go through the same normalization as include lookups, so a folder path typed
        // with `/` on Windows still matches includes joined with `\`.
        files: all.iter().map(|p| (normalize(p).to_string_lossy().to_lowercase(), p.clone())).collect(),
        matched: Vec::new(),
    };
    let mut tocs = Vec::new();
    for path in &all {
        // Only files directly in the addon folder can be its .toc or Bindings.xml.
        if path.parent() != Some(folder_path) {
            continue;
        }
        let name_lc = path.file_name()?.to_string_lossy().to_lowercase();
        if is_fingerprint_toc(&folder_lc, &name_lc) {
            tocs.push(path.clone());
        } else if name_lc == "bindings.xml" {
            scanner.matched.push(path.clone());
        }
    }
    for toc in tocs {
        scanner.process(&toc);
    }
    if scanner.matched.is_empty() {
        return None;
    }

    let mut hashes: Vec<u32> = scanner
        .matched
        .iter()
        .filter_map(|p| std::fs::read(p).ok())
        .map(|bytes| normalized_hash(&bytes))
        .collect();
    hashes.sort_unstable();
    let joined: String = hashes.iter().map(u32::to_string).collect();
    Some(normalized_hash(joined.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prints fingerprints for a real AddOns folder:
    /// `TUXPACK_ADDONS_DIR=... cargo test print_fingerprints -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn print_fingerprints() {
        let dir = PathBuf::from(std::env::var("TUXPACK_ADDONS_DIR").expect("set TUXPACK_ADDONS_DIR"));
        let mut folders: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
        folders.sort();
        for folder in folders.iter().filter(|p| p.is_dir()) {
            let mut files = Vec::new();
            list_files(folder, &mut files);
            println!(
                "{:<28} {:>12?}  ({} files in folder)",
                folder.file_name().unwrap().to_string_lossy(),
                folder_fingerprint(folder),
                files.len()
            );
        }
    }

    #[test]
    fn murmur2_matches_reference_crate() {
        let data: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
        for len in 0..40 {
            assert_eq!(murmur2(&data[..len], 1), ::murmur2::murmur2(&data[..len], 1), "len {len}");
        }
        assert_eq!(murmur2(&data, 1), ::murmur2::murmur2(&data, 1));
    }

    #[test]
    fn normalization_ignores_whitespace() {
        assert_eq!(normalized_hash(b"local x = 1\r\n"), normalized_hash(b"localx=1"));
        assert_ne!(normalized_hash(b"local x = 1"), normalized_hash(b"local x = 2"));
    }

    #[test]
    fn recognizes_flavored_tocs() {
        assert!(is_fingerprint_toc("questie", "questie.toc"));
        assert!(is_fingerprint_toc("questie", "questie_forever.toc"));
        assert!(is_fingerprint_toc("questie", "questie-mainline.toc"));
        assert!(!is_fingerprint_toc("questie", "questie_readables.toc"));
        assert!(!is_fingerprint_toc("questie", "questiedb.toc"));
    }

    #[test]
    fn follows_includes_case_insensitively() {
        let root = std::env::temp_dir().join(format!("tuxpack-fp-{}", std::process::id()));
        let dir = root.join("Foo");
        std::fs::create_dir_all(dir.join("Libs")).unwrap();
        std::fs::write(dir.join("Foo.toc"), "## Title: Foo\n# comment.lua\nlibs\\embeds.xml\nFoo.lua\n").unwrap();
        std::fs::write(
            dir.join("Libs/Embeds.xml"),
            "<Ui><!-- <Script file=\"Skip.lua\"/> -->\n<Script file=\"Lib.lua\"/>\n<Include file=\"..\\Escape.xml\"/></Ui>",
        )
        .unwrap();
        std::fs::write(dir.join("Libs/Lib.lua"), "lib").unwrap();
        std::fs::write(dir.join("Libs/Skip.lua"), "skip").unwrap();
        std::fs::write(dir.join("Foo.lua"), "foo").unwrap();
        std::fs::write(dir.join("Unused.lua"), "unused").unwrap();

        let fp = folder_fingerprint(&dir).unwrap();

        // Files nothing includes don't affect the fingerprint.
        std::fs::write(dir.join("Unused.lua"), "changed").unwrap();
        std::fs::write(dir.join("Libs/Skip.lua"), "changed").unwrap();
        assert_eq!(folder_fingerprint(&dir), Some(fp));
        // Included files do.
        std::fs::write(dir.join("Libs/Lib.lua"), "changed").unwrap();
        assert_ne!(folder_fingerprint(&dir), Some(fp));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
