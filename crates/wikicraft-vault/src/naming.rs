//! File name and permalink rules, matching advanced-memory-mcp (memops) v1.11.0
//! `permalink_utils.py`, so notes written here look like notes memops wrote.

use crate::error::VaultError;
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Turn a note title into a file name (without extension).
pub fn sanitize_filename(title: &str) -> String {
    if title.trim().is_empty() {
        return "untitled".to_string();
    }
    let mut out = String::with_capacity(title.len());
    for c in title.chars() {
        let mapped = match c {
            ':' => Some('-'),
            '.' | '<' | '>' | '"' | '/' | '\\' | '|' | '?' | '*' | '&' => Some('_'),
            '@' | '#' | '$' | '%' | '^' | '(' | ')' | '!' | '~' | '`' | ',' | ';' | '\'' | '['
            | ']' | '{' | '}' | '=' | '+' => None,
            // memops only maps the space; any other whitespace would break a file name.
            c if c.is_whitespace() => Some('_'),
            c if c.is_control() => None,
            c => Some(c),
        };
        match mapped {
            // Runs of underscores collapse to one.
            Some('_') if out.ends_with('_') => {}
            Some(c) => out.push(c),
            None => {}
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        return "untitled".to_string();
    }
    if trimmed.chars().count() > 100 {
        let cut: String = trimmed.chars().take(100).collect();
        return cut.trim_end_matches('_').to_string();
    }
    trimmed.to_string()
}

fn fold_diacritics(c: char, out: &mut String) {
    let lower = c.to_lowercase().next().unwrap_or(c);
    let direct = match lower {
        '\u{f8}' => Some('o'),
        '\u{e5}' | '\u{e0}' | '\u{e4}' => Some('a'),
        '\u{fc}' => Some('u'),
        '\u{e9}' | '\u{e8}' | '\u{ea}' => Some('e'),
        '\u{e7}' => Some('c'),
        '\u{f1}' => Some('n'),
        '\u{f6}' => Some('o'),
        _ => None,
    };
    match direct {
        Some(d) => out.push(d),
        None => out.extend(std::iter::once(c).nfd().filter(|m| !is_combining_mark(*m))),
    }
}

/// The permalink memops derives from a note's relative path.
pub fn generate_permalink(rel_path: &str) -> String {
    let path = rel_path.replace('\\', "/");
    let name_start = path.rfind('/').map(|i| i + 1).unwrap_or(0);
    let base = match path[name_start..].rfind('.') {
        Some(dot) if dot > 0 => &path[..name_start + dot],
        _ => path.as_str(),
    };

    let mut folded = String::with_capacity(base.len());
    for c in base.chars() {
        fold_diacritics(c, &mut folded);
    }

    let mut clean = String::with_capacity(folded.len());
    let mut prev: Option<char> = None;
    for c in folded.chars() {
        // camelCase becomes camel-case.
        if c.is_ascii_uppercase() && prev.is_some_and(|p| p.is_ascii_lowercase()) {
            clean.push('-');
        }
        prev = Some(c);
        for l in c.to_lowercase() {
            let l = if l == ' ' || l == '_' { '-' } else { l };
            if l == '-' {
                if !clean.ends_with('-') {
                    clean.push('-');
                }
            } else if l.is_alphanumeric() || l == '/' {
                clean.push(l);
            }
        }
    }

    clean
        .split('/')
        .map(|s| s.trim_matches('-'))
        .collect::<Vec<_>>()
        .join("/")
}

/// A folder name the indexer skips, so a note must never be written into it.
pub(crate) fn skipped_dir(name: &str) -> bool {
    name.starts_with('.') || name == "target" || name == "node_modules"
}

/// Normalise a folder given by a caller: forward slashes, no leading or trailing slash.
/// Refuses anything that would leave the vault or land in a folder the indexer skips.
pub fn clean_folder(folder: &str) -> Result<String, VaultError> {
    let norm = folder.trim().replace('\\', "/");
    if norm.contains(':') {
        return Err(VaultError::Config(format!(
            "folder {folder:?} must be a path inside the vault"
        )));
    }
    let mut parts: Vec<&str> = Vec::new();
    for seg in norm.split('/').map(str::trim).filter(|s| !s.is_empty()) {
        if seg == ".." || skipped_dir(seg) {
            return Err(VaultError::Config(format!(
                "folder {folder:?} is outside the vault or in a folder that is not indexed"
            )));
        }
        parts.push(seg);
    }
    Ok(parts.join("/"))
}

/// Where a note with this title lives in this folder: `<folder>/<sanitized title>.md`.
pub fn note_rel_path(folder: &str, title: &str) -> Result<String, VaultError> {
    let folder = clean_folder(folder)?;
    let name = format!("{}.md", sanitize_filename(title));
    Ok(if folder.is_empty() {
        name
    } else {
        format!("{folder}/{name}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::VaultError;

    #[test]
    fn sanitize_filename_memops_examples() {
        assert_eq!(
            sanitize_filename("Meeting: 2024-01-15 14:30"),
            "Meeting-_2024-01-15_14-30"
        );
        assert_eq!(
            sanitize_filename("Version 2.1 Release Notes"),
            "Version_2_1_Release_Notes"
        );
        assert_eq!(
            sanitize_filename("Project Alpha/Beta"),
            "Project_Alpha_Beta"
        );
    }

    #[test]
    fn sanitize_filename_matches_a_real_vault_file() {
        assert_eq!(
            sanitize_filename("Robofang & Yahboom: The Physical Agency Mesh"),
            "Robofang_Yahboom-_The_Physical_Agency_Mesh"
        );
    }

    #[test]
    fn sanitize_filename_edge_cases() {
        assert_eq!(sanitize_filename(""), "untitled");
        assert_eq!(sanitize_filename("   "), "untitled");
        assert_eq!(sanitize_filename("a (b) [c] {d}!"), "a_b_c_d");
        assert_eq!(sanitize_filename("日本語 ノート"), "日本語_ノート");
        assert_eq!(sanitize_filename("what? <no> \"way\" | *"), "what_no_way");
        assert_eq!(sanitize_filename("line\nbreak\ttab"), "line_break_tab");
        let long = sanitize_filename(&"abc ".repeat(40));
        assert_eq!(
            long.chars().count(),
            99,
            "cut at 100, then the trailing _ goes"
        );
        assert!(long.ends_with("abc"));
    }

    #[test]
    fn generate_permalink_memops_examples() {
        assert_eq!(generate_permalink("docs/My Feature.md"), "docs/my-feature");
        assert_eq!(generate_permalink("specs/API_v2.md"), "specs/api-v2");
        assert_eq!(
            generate_permalink("design/unified_model_refactor.md"),
            "design/unified-model-refactor"
        );
        assert_eq!(generate_permalink("中文/测试文档.md"), "中文/测试文档");
    }

    #[test]
    fn generate_permalink_real_and_accented() {
        assert_eq!(
            generate_permalink("robotics/Robofang_Yahboom-_The_Physical_Agency_Mesh.md"),
            "robotics/robofang-yahboom-the-physical-agency-mesh"
        );
        assert_eq!(
            generate_permalink("Müller/Café Niño.md"),
            "muller/cafe-nino"
        );
        assert_eq!(generate_permalink("a\\b\\camelCase.md"), "a/b/camel-case");
        assert_eq!(generate_permalink("x/-lead-.md"), "x/lead");
    }

    #[test]
    fn note_rel_path_builds_and_normalises() {
        assert_eq!(
            note_rel_path("inbox", "My Note").unwrap(),
            "inbox/My_Note.md"
        );
        assert_eq!(note_rel_path("a\\b/", "T").unwrap(), "a/b/T.md");
        assert_eq!(note_rel_path("/a/", "T").unwrap(), "a/T.md");
        assert_eq!(note_rel_path("", "T").unwrap(), "T.md");
    }

    #[test]
    fn note_rel_path_refuses_escapes_and_skipped_folders() {
        for bad in [
            "../x",
            "a/../../x",
            "C:\\x",
            "C:/x",
            ".git/x",
            "a/.trash",
            "target",
            "x/node_modules",
        ] {
            assert!(
                matches!(note_rel_path(bad, "T"), Err(VaultError::Config(_))),
                "{bad}"
            );
        }
    }
}
