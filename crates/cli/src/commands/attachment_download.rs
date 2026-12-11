//! File names, output targets and result rows for the attachment download
//! commands: `jira attachment download` and `confluence attachment download`.
//!
//! Both commands write a name that the server supplies into a directory that
//! the user chose. The rules that keep that name inside the directory are in
//! this module, so that the two commands cannot drift apart.

use std::collections::HashSet;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Serialize;

use crate::commands::common::looks_binary;

/// Characters Windows forbids in a filename. Stripped even on Unix, because the
/// downloaded file may later be synced or copied to a Windows machine.
const ILLEGAL_CHARS: [char; 7] = ['<', '>', ':', '"', '|', '?', '*'];

/// Reserved DOS device names. A file named `CON` is unopenable on Windows.
const RESERVED_STEMS: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Invisible format characters: zero-width characters, direction marks, and
/// the bidirectional embeddings, overrides and isolates. They are not control
/// characters, but they change how a name looks: `x\u{202E}gnp.exe` shows as
/// `xexe.png`.
fn is_invisible_format(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

/// Remove the characters that can change the state of a terminal, or the way
/// text shows on it, from a value that the server chose.
pub(crate) fn printable(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control() && !is_invisible_format(*c))
        .collect()
}

/// Most filesystems cap a single path component at 255 bytes.
pub(crate) const MAX_FILENAME_BYTES: usize = 255;

/// Longest id prefix worth spending on disambiguation.
const MAX_ID_PREFIX: usize = 32;

/// Split a filename into (stem, extension), where the extension keeps its dot.
/// A leading dot is treated as part of the stem, so `.gitignore` has no extension.
fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// Keep only the characters of a server-supplied id that are safe in a file
/// name. The id comes from a response, so it is not trusted.
fn filtered_id(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(MAX_ID_PREFIX)
        .collect()
}

fn fallback_name(fallback_id: &str) -> String {
    let id = filtered_id(fallback_id);
    if id.is_empty() {
        "attachment".to_string()
    } else {
        format!("attachment-{id}")
    }
}

fn guard_reserved(name: &str) -> String {
    let (stem, ext) = split_ext(name);
    if RESERVED_STEMS.iter().any(|r| stem.eq_ignore_ascii_case(r)) {
        format!("{stem}_{ext}")
    } else {
        name.to_string()
    }
}

/// Assemble `stem + suffix + ext` within the filesystem's per-component byte
/// budget, trimming the stem (never the suffix) on a char boundary.
fn fit_filename(stem: &str, suffix: &str, ext: &str) -> String {
    // An extension that leaves no room for the suffix is dropped. Else
    // `suffix + ext` alone can be longer than the limit, and the write fails.
    let ext = if suffix.len() + ext.len() >= MAX_FILENAME_BYTES {
        ""
    } else {
        ext
    };
    let budget = MAX_FILENAME_BYTES.saturating_sub(suffix.len() + ext.len());
    let mut end = budget.min(stem.len());
    while end > 0 && !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{suffix}{ext}", &stem[..end])
}

fn truncate_filename(name: &str) -> String {
    if name.len() <= MAX_FILENAME_BYTES {
        return name.to_string();
    }
    let (stem, ext) = split_ext(name);
    // An absurdly long "extension" is not worth preserving.
    let ext = if ext.len() < MAX_FILENAME_BYTES / 2 {
        ext
    } else {
        ""
    };
    let out = fit_filename(stem, "", ext);
    if out.is_empty() || out == ext {
        "attachment".to_string()
    } else {
        out
    }
}

/// Reduce a server-supplied attachment filename to exactly ONE safe path segment.
///
/// This is the single choke point that makes `dir.join(safe_filename(..))`
/// incapable of escaping `dir`: the result provably contains no `/` and no `\`,
/// and is never empty, `.` or `..`. Everything the server sends is untrusted, and
/// a compromised or malicious instance could answer with `../../.ssh/authorized_keys`.
pub(crate) fn safe_filename(raw: &str, fallback_id: &str) -> String {
    // Splitting on both separators collapses `../../etc/passwd`, `/etc/passwd`
    // and `..\..\Windows\evil.dll` to their basename. Backslash counts even on
    // Unix because the server, not the local OS, chose the string.
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && !is_invisible_format(*c) && !ILLEGAL_CHARS.contains(c))
        .collect();
    // Windows silently drops trailing dots and spaces, which would otherwise let
    // `evil.exe. ` land on disk as `evil.exe`.
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']).trim();
    // `-` is a valid name, but it is the stdout of `--output -`, and a file
    // named `-` is hard to use in a shell.
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." || trimmed == "-" {
        return fallback_name(fallback_id);
    }
    truncate_filename(&guard_reserved(trimmed))
}

/// Join a sanitized server filename onto a caller-supplied directory. The result
/// is always a direct child of `dir`.
pub(crate) fn resolve_download_path(dir: &Path, raw_filename: &str, fallback_id: &str) -> PathBuf {
    dir.join(safe_filename(raw_filename, fallback_id))
}

/// What `--output` asked for, decided without touching the filesystem.
#[derive(Debug, PartialEq)]
pub(crate) enum TargetSpec {
    /// `--output -`: stream bytes to stdout and print nothing else.
    Stdout,
    /// `--output <PATH>`: used verbatim, the user's own path is trusted.
    Explicit(PathBuf),
    /// No `--output`: the sanitized server filename, in the current directory.
    ServerNamedInCwd,
}

pub(crate) fn resolve_single_target(output: Option<&Path>) -> TargetSpec {
    match output {
        None => TargetSpec::ServerNamedInCwd,
        Some(p) if p == Path::new("-") => TargetSpec::Stdout,
        Some(p) => TargetSpec::Explicit(p.to_path_buf()),
    }
}

/// The file names already used in one bulk download.
///
/// Two attachments can share a name. Without this, the second silently
/// clobbers the first. The comparison ignores case, because the default file
/// systems of macOS and Windows do: `A.png` and `a.png` are one file there.
#[derive(Debug, Default)]
pub(crate) struct UsedNames {
    lowercase: HashSet<String>,
}

impl UsedNames {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn is_taken(&self, name: &str) -> bool {
        self.lowercase.contains(&name.to_lowercase())
    }

    /// Return a free name for `filename`, and record it as used.
    ///
    /// A taken name gets the attachment id as a prefix (`10002-dup.png`), then
    /// a counter (`10002-dup-2.png`). Every candidate goes through
    /// `fit_filename`, so the name stays within the per-component byte limit,
    /// and the id is filtered, because it comes from a server response.
    pub(crate) fn claim(&mut self, filename: &str, id: &str) -> String {
        let name = self.free_name(filename, id);
        self.lowercase.insert(name.to_lowercase());
        name
    }

    fn free_name(&self, filename: &str, id: &str) -> String {
        if !self.is_taken(filename) {
            return filename.to_string();
        }

        let (stem, ext) = split_ext(filename);
        let id_prefix = filtered_id(id);

        let base = if id_prefix.is_empty() {
            filename.to_string()
        } else {
            let prefixed = fit_filename(&format!("{id_prefix}-{stem}"), "", ext);
            if !self.is_taken(&prefixed) {
                return prefixed;
            }
            prefixed
        };

        let (base_stem, base_ext) = split_ext(&base);
        let mut n = 2usize;
        loop {
            let candidate = fit_filename(base_stem, &format!("-{n}"), base_ext);
            if !self.is_taken(&candidate) {
                return candidate;
            }
            n += 1;
        }
    }
}

/// One line of the bulk download result.
#[derive(Debug, Serialize)]
pub(crate) struct DownloadRow {
    pub id: String,
    pub filename: String,
    pub size: u64,
    pub path: String,
    pub status: String,
}

impl DownloadRow {
    // The id and the error come from the server. `printable` keeps escape
    // sequences in them off the terminal. The filename is from
    // `safe_filename`, which removed them already.
    pub(crate) fn ok(id: &str, filename: String, size: u64, path: &Path) -> Self {
        Self {
            id: printable(id),
            filename,
            size,
            path: path.display().to_string(),
            status: "ok".to_string(),
        }
    }

    pub(crate) fn failed(id: &str, filename: String, path: &str, err: &anyhow::Error) -> Self {
        Self {
            id: printable(id),
            filename,
            size: 0,
            path: path.to_string(),
            status: printable(&format!("failed: {err:#}")),
        }
    }
}

/// Refuse binary bytes for a terminal, with the rule of `api`.
///
/// Text goes through, so `--output -` still shows a text attachment. Binary
/// bytes, or text with escape or other control bytes, could change the state
/// of the terminal, and the server chose them.
fn check_terminal_output(is_terminal: bool, bytes: &[u8]) -> Result<()> {
    if is_terminal && looks_binary(bytes) {
        bail!(
            "Refusing to write {} bytes of binary content to a terminal. \
             Redirect stdout, or use --output <FILE>.",
            bytes.len()
        );
    }
    Ok(())
}

/// Write the attachment bytes to stdout, and nothing else.
///
/// The stream has to stay byte-exact for pipes. Logs go to stderr (see
/// `main::init_tracing`).
pub(crate) fn write_stdout(bytes: &[u8]) -> Result<()> {
    let stdout = std::io::stdout();
    check_terminal_output(stdout.is_terminal(), bytes)?;
    let mut out = stdout.lock();
    out.write_all(bytes)
        .context("Failed to write attachment to stdout")?;
    out.flush().context("Failed to flush stdout")?;
    tracing::debug!(bytes = bytes.len(), "Attachment written to stdout");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const FALLBACK: &str = "10001";

    #[test]
    fn safe_filename_passes_through_plain_name() {
        assert_eq!(safe_filename("report.pdf", FALLBACK), "report.pdf");
    }

    // The whole point of the helper: a hostile filename cannot escape the target
    // directory, because the result is a single path segment.
    #[test]
    fn safe_filename_strips_unix_traversal() {
        assert_eq!(safe_filename("../../etc/passwd", FALLBACK), "passwd");
    }

    #[test]
    fn safe_filename_strips_windows_traversal() {
        assert_eq!(
            safe_filename(r"..\..\Windows\System32\evil.dll", FALLBACK),
            "evil.dll"
        );
    }

    #[test]
    fn safe_filename_absolute_path_becomes_basename() {
        assert_eq!(safe_filename("/etc/shadow", FALLBACK), "shadow");
    }

    #[test]
    fn safe_filename_dot_dot_uses_fallback() {
        assert_eq!(safe_filename("..", FALLBACK), "attachment-10001");
    }

    #[test]
    fn safe_filename_single_dot_uses_fallback() {
        assert_eq!(safe_filename(".", FALLBACK), "attachment-10001");
    }

    #[test]
    fn safe_filename_empty_uses_fallback() {
        assert_eq!(safe_filename("", FALLBACK), "attachment-10001");
    }

    #[test]
    fn safe_filename_whitespace_only_uses_fallback() {
        assert_eq!(safe_filename("   ", FALLBACK), "attachment-10001");
    }

    // A trailing separator leaves an empty basename.
    #[test]
    fn safe_filename_trailing_separator_uses_fallback() {
        assert_eq!(safe_filename("evil/", FALLBACK), "attachment-10001");
    }

    #[test]
    fn safe_filename_empty_fallback_id_still_yields_a_name() {
        assert_eq!(safe_filename("", ""), "attachment");
    }

    // A Confluence id has letters (`att10001`); it stays as it is.
    #[test]
    fn safe_filename_keeps_a_confluence_id_in_the_fallback() {
        assert_eq!(safe_filename("", "att10001"), "attachment-att10001");
    }

    // The fallback id comes from the server. A path in it must not reach the
    // file name: `attachment-../../x` would leave the target directory.
    #[test]
    fn safe_filename_filters_a_hostile_fallback_id() {
        let name = safe_filename("", "../../x");
        assert_eq!(name, "attachment-x");
        let name = safe_filename("..", r"..\..\evil");
        assert_eq!(name, "attachment-evil");
    }

    #[test]
    fn safe_filename_strips_control_chars() {
        assert_eq!(safe_filename("a\0b\nc.txt", FALLBACK), "abc.txt");
    }

    #[test]
    fn safe_filename_strips_windows_illegal_chars() {
        assert_eq!(safe_filename("a:b|c?.txt", FALLBACK), "abc.txt");
    }

    // Windows silently drops trailing dots and spaces, so strip them ourselves.
    #[test]
    fn safe_filename_strips_trailing_dot_and_space() {
        assert_eq!(safe_filename("evil.exe. ", FALLBACK), "evil.exe");
    }

    #[test]
    fn safe_filename_windows_reserved_device_is_suffixed() {
        assert_eq!(safe_filename("CON", FALLBACK), "CON_");
        assert_eq!(safe_filename("nul.txt", FALLBACK), "nul_.txt");
    }

    #[test]
    fn safe_filename_preserves_unicode() {
        assert_eq!(
            safe_filename("naïve spec – v2.pdf", FALLBACK),
            "naïve spec – v2.pdf"
        );
    }

    #[test]
    fn safe_filename_truncates_overlong_name_on_char_boundary() {
        let long = format!("{}.pdf", "é".repeat(400));
        let out = safe_filename(&long, FALLBACK);
        assert!(out.len() <= MAX_FILENAME_BYTES, "len was {}", out.len());
        assert!(out.ends_with(".pdf"));
        // Truncating mid-codepoint would have panicked or produced invalid UTF-8.
        assert!(out.chars().all(|c| c == 'é' || ".pdf".contains(c)));
    }

    #[test]
    fn resolve_download_path_never_escapes_dir() {
        let dir = Path::new("/tmp/out");
        let hostile = [
            "../../etc/passwd",
            r"..\..\Windows\evil.dll",
            "/etc/shadow",
            "..",
            ".",
            "",
            "   ",
            "evil/",
            "a\0b.txt",
        ];
        for raw in hostile {
            for id in [FALLBACK, "../../x", r"..\y", "a/b"] {
                let p = resolve_download_path(dir, raw, id);
                assert!(p.starts_with(dir), "{raw} escaped to {}", p.display());
                assert_eq!(
                    p.components().count(),
                    dir.components().count() + 1,
                    "{raw} produced extra components: {}",
                    p.display()
                );
            }
        }
    }

    proptest! {
        // Whatever the server sends, the result is one usable path segment.
        #[test]
        fn prop_safe_filename_is_a_single_segment(raw in ".*", id in ".*") {
            let out = safe_filename(&raw, &id);
            prop_assert!(!out.is_empty());
            prop_assert!(!out.contains('/'));
            prop_assert!(!out.contains('\\'));
            prop_assert!(out != "." && out != "..");
            prop_assert!(out.len() <= MAX_FILENAME_BYTES);
        }

        // The same holds for a name that `claim` changes, for any id.
        #[test]
        fn prop_claimed_name_is_a_single_segment(raw in ".*", id in ".*") {
            let mut used = UsedNames::new();
            let first = used.claim(&safe_filename(&raw, &id), &id);
            let second = used.claim(&safe_filename(&raw, &id), &id);
            for out in [first.as_str(), second.as_str()] {
                prop_assert!(!out.is_empty());
                prop_assert!(!out.contains('/'));
                prop_assert!(!out.contains('\\'));
                prop_assert!(out != "." && out != "..");
                prop_assert!(out.len() <= MAX_FILENAME_BYTES);
            }
            // The second name is a different file, also where case is ignored.
            prop_assert_ne!(first.to_lowercase(), second.to_lowercase());
        }
    }

    #[test]
    fn single_target_dash_is_stdout() {
        assert_eq!(
            resolve_single_target(Some(Path::new("-"))),
            TargetSpec::Stdout
        );
    }

    // The user's own path is trusted, exactly like `curl -o`.
    #[test]
    fn single_target_explicit_path_used_verbatim() {
        assert_eq!(
            resolve_single_target(Some(Path::new("../out.bin"))),
            TargetSpec::Explicit(PathBuf::from("../out.bin"))
        );
    }

    #[test]
    fn single_target_none_is_server_named() {
        assert_eq!(resolve_single_target(None), TargetSpec::ServerNamedInCwd);
    }

    fn used(names: &[&str]) -> UsedNames {
        let mut used = UsedNames::new();
        for name in names {
            used.claim(name, "");
        }
        used
    }

    #[test]
    fn unique_name_passes_through_when_free() {
        let mut used = UsedNames::new();
        assert_eq!(used.claim("dup.png", "10002"), "dup.png");
    }

    #[test]
    fn unique_name_prefixes_id_on_collision() {
        let mut used = used(&["dup.png"]);
        assert_eq!(used.claim("dup.png", "10002"), "10002-dup.png");
    }

    #[test]
    fn unique_name_appends_counter_when_id_prefix_also_taken() {
        let mut used = used(&["dup.png", "10002-dup.png"]);
        assert_eq!(used.claim("dup.png", "10002"), "10002-dup-2.png");
    }

    // A second file `A.png` next to `a.png` is the same file on macOS and
    // Windows. Without the case-insensitive check, --force overwrote the first.
    #[test]
    fn unique_name_ignores_case() {
        let mut used = used(&["a.png"]);
        assert_eq!(used.claim("A.png", "att2"), "att2-A.png");
        assert_eq!(used.claim("ATT2-a.PNG", "att3"), "att3-ATT2-a.PNG");
    }

    // A claimed name is recorded, so a third file with the same name moves on.
    #[test]
    fn claim_records_the_generated_name() {
        let mut used = UsedNames::new();
        assert_eq!(used.claim("dup.png", "7"), "dup.png");
        assert_eq!(used.claim("dup.png", "7"), "7-dup.png");
        assert_eq!(used.claim("dup.png", "7"), "7-dup-2.png");
        assert_eq!(used.claim("7-dup.png", "8"), "8-7-dup.png");
    }

    // A hostile id must not be able to smuggle a path separator into the
    // disambiguated filename.
    #[test]
    fn unique_name_strips_path_chars_from_a_hostile_id() {
        let mut used = used(&["dup.txt"]);
        let name = used.claim("dup.txt", "../../owned");
        assert!(!name.contains('/'), "got {name}");
        assert!(!name.contains('\\'), "got {name}");
        assert_eq!(name, "owned-dup.txt");
    }

    #[test]
    fn unique_name_falls_back_to_counter_when_id_is_unusable() {
        let mut used = used(&["dup.txt"]);
        assert_eq!(used.claim("dup.txt", "///"), "dup-2.txt");
    }

    // Disambiguating must not push the name past the per-component byte limit,
    // which would make the write fail with ENAMETOOLONG.
    #[test]
    fn unique_name_stays_within_the_byte_limit() {
        let long = safe_filename(&format!("{}.png", "a".repeat(400)), FALLBACK);
        assert_eq!(long.len(), MAX_FILENAME_BYTES);
        let mut used = used(&[long.as_str()]);
        let name = used.claim(&long, "10002");
        assert!(name.len() <= MAX_FILENAME_BYTES, "len was {}", name.len());
        assert!(name.starts_with("10002-"));
        assert!(name.ends_with(".png"));
    }

    #[test]
    fn terminal_gets_text_but_not_binary() {
        assert!(check_terminal_output(true, b"plain text\n").is_ok());
        let err = check_terminal_output(true, b"\x89PNG\r\n\x1a\n\x00").unwrap_err();
        assert!(err.to_string().contains("terminal"), "got {err}");
        // An escape sequence is text to UTF-8, but it drives the terminal.
        assert!(check_terminal_output(true, b"\x1b]0;title\x07").is_err());
    }

    #[test]
    fn a_pipe_gets_every_byte() {
        assert!(check_terminal_output(false, b"\x89PNG\r\n\x1a\n\x00").is_ok());
    }

    // A server id or error body with an escape sequence must not reach the
    // terminal through a row.
    #[test]
    fn rows_remove_control_characters_from_server_values() {
        let row = DownloadRow::ok(
            "x\u{1b}]0;PWNED\u{7}",
            "a.png".to_string(),
            1,
            Path::new("a.png"),
        );
        assert_eq!(row.id, "x]0;PWNED");
        let err = anyhow::anyhow!("body \u{1b}[31mRED").context("Failed to download attachment 7");
        let row = DownloadRow::failed("7\u{202E}", "a.png".to_string(), "./a.png", &err);
        assert_eq!(row.id, "7");
        assert_eq!(
            row.status,
            "failed: Failed to download attachment 7: body [31mRED"
        );
    }

    // `x\u{202E}gnp.exe` shows as `xexe.png`, but it is an `.exe` file.
    #[test]
    fn safe_filename_removes_bidi_and_zero_width_characters() {
        assert_eq!(safe_filename("x\u{202E}gnp.exe", FALLBACK), "xgnp.exe");
        assert_eq!(
            safe_filename("a\u{200B}b\u{2066}c\u{FEFF}.txt", FALLBACK),
            "abc.txt"
        );
        assert_eq!(safe_filename("\u{202E}", FALLBACK), "attachment-10001");
    }

    #[test]
    fn safe_filename_does_not_name_a_file_dash() {
        assert_eq!(safe_filename("-", FALLBACK), "attachment-10001");
        assert_eq!(safe_filename("dir/-", FALLBACK), "attachment-10001");
        assert_eq!(safe_filename("-rf.txt", FALLBACK), "-rf.txt");
    }

    // A 255-byte name with a 254-byte extension: the counter suffix plus that
    // extension is longer than the limit, so the extension is dropped.
    #[test]
    fn unique_name_with_an_overlong_extension_stays_within_the_limit() {
        let name = format!("a.{}", "b".repeat(253));
        assert_eq!(name.len(), MAX_FILENAME_BYTES);
        assert_eq!(safe_filename(&name, FALLBACK), name);
        let mut used = used(&[name.as_str()]);
        let second = used.claim(&name, "a");
        let third = used.claim(&name, "a");
        for out in [&second, &third] {
            assert!(out.len() <= MAX_FILENAME_BYTES, "len was {}", out.len());
            assert!(!out.is_empty());
        }
        assert_ne!(second.to_lowercase(), name.to_lowercase());
        assert_ne!(third.to_lowercase(), second.to_lowercase());
    }

    #[test]
    fn failed_row_has_the_whole_error_chain() {
        let err = anyhow::anyhow!("HTTP 500").context("Failed to download attachment 7");
        let row = DownloadRow::failed("7", "a.png".to_string(), "./a.png", &err);
        assert_eq!(
            row.status,
            "failed: Failed to download attachment 7: HTTP 500"
        );
        assert_eq!(row.size, 0);
    }
}
