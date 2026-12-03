//! Reading one note: decoding, frontmatter, title, tags, links.

use crate::links::extract_wiki_links;
use serde_json::Value;

/// What the index needs to know about one note file.
#[derive(Debug, Clone)]
pub struct ParsedNote {
    pub title: String,
    pub permalink: Option<String>,
    pub note_type: Option<String>,
    pub tags: Vec<String>,
    /// The frontmatter as a JSON object, `{}` when there is none or it could not be read.
    pub frontmatter_json: String,
    /// The text after the frontmatter block, or the whole text when there is no valid block.
    pub body: String,
    pub links: Vec<String>,
    /// Set when the file was indexed but something in it could not be read as intended.
    pub warning: Option<String>,
}

/// Decode file bytes as UTF-8, dropping a leading BOM. The flag is true when invalid bytes
/// had to be replaced.
pub fn decode(bytes: &[u8]) -> (String, bool) {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_string(), false),
        Err(_) => (String::from_utf8_lossy(bytes).into_owned(), true),
    }
}

enum Frontmatter<'a> {
    None,
    Unterminated,
    Found { yaml: &'a str, body: &'a str },
}

fn is_marker(line: &str) -> bool {
    line.trim_end_matches(['\r', '\n']) == "---"
}

/// A frontmatter block is a first line `---` up to the next line that is exactly `---`.
fn split_frontmatter(text: &str) -> Frontmatter<'_> {
    let mut lines = text.split_inclusive('\n');
    let first = match lines.next() {
        Some(l) if is_marker(l) => l,
        _ => return Frontmatter::None,
    };
    let yaml_start = first.len();
    let mut offset = yaml_start;
    for line in lines {
        if is_marker(line) {
            return Frontmatter::Found {
                yaml: &text[yaml_start..offset],
                body: &text[offset + line.len()..],
            };
        }
        offset += line.len();
    }
    Frontmatter::Unterminated
}

/// `(frontmatter block exactly as written, rest)`. The first part is empty when the text does
/// not start with a closed `---` block. Used by edits, which must not touch that block.
pub(crate) fn split_raw(text: &str) -> (&str, &str) {
    match split_frontmatter(text) {
        Frontmatter::Found { body, .. } => (&text[..text.len() - body.len()], body),
        _ => ("", text),
    }
}

fn scalar_to_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn clean_tag(raw: &str) -> Option<String> {
    let t = raw.trim().trim_start_matches('#').trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

fn read_tags(v: Option<&Value>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |t: Option<String>| {
        if let Some(t) = t {
            if !out.contains(&t) {
                out.push(t);
            }
        }
    };
    match v {
        Some(Value::Array(items)) => {
            for item in items {
                push(scalar_to_string(item).and_then(|s| clean_tag(&s)));
            }
        }
        Some(Value::String(s)) => {
            for part in s.split(',') {
                push(clean_tag(part));
            }
        }
        Some(other) => push(scalar_to_string(other).and_then(|s| clean_tag(&s))),
        None => {}
    }
    out
}

fn string_field(fm: &Value, key: &str) -> Option<String> {
    fm.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub(crate) fn file_stem(rel_path: &str) -> String {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_string(),
        _ => name.to_string(),
    }
}

fn first_heading(body: &str) -> Option<String> {
    body.lines()
        .find_map(|l| l.strip_prefix("# "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Parse the text of one note. Never fails: what cannot be read is reported in `warning`
/// and the note is still usable with the whole text as its body.
pub fn parse_note(rel_path: &str, text: &str) -> ParsedNote {
    let mut warning = None;
    let mut fm = Value::Object(serde_json::Map::new());
    let mut body = text;

    match split_frontmatter(text) {
        Frontmatter::None => {}
        Frontmatter::Unterminated => {
            warning = Some("frontmatter block is not closed".to_string());
        }
        Frontmatter::Found { yaml, body: rest } => {
            let parsed = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(yaml)
                .map_err(|e| e.to_string())
                .and_then(|y| serde_json::to_value(y).map_err(|e| e.to_string()));
            match parsed {
                Ok(Value::Object(map)) => {
                    fm = Value::Object(map);
                    body = rest;
                }
                Ok(Value::Null) => body = rest,
                Ok(_) => warning = Some("frontmatter is not a key/value block".to_string()),
                Err(e) => warning = Some(format!("frontmatter could not be read: {e}")),
            }
        }
    }

    let title = string_field(&fm, "title")
        .or_else(|| first_heading(body))
        .unwrap_or_else(|| file_stem(rel_path));

    ParsedNote {
        title,
        permalink: string_field(&fm, "permalink"),
        note_type: string_field(&fm, "type"),
        tags: read_tags(fm.get("tags")),
        frontmatter_json: fm.to_string(),
        body: body.to_string(),
        links: extract_wiki_links(body),
        warning,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEMOPS: &str = "---\ntitle: 'Robofang & Yahboom: The Mesh'\ntype: note\npermalink: robotics/robofang-yahboom\ntags:\n- RoboFang\n- Yahboom\n---\n\nBody with [[Bumi MCP]] and [[fleet|the fleet]] and [[Bumi MCP]].\n";

    #[test]
    fn frontmatter_full() {
        let n = parse_note("robotics/Robofang.md", MEMOPS);
        assert_eq!(n.title, "Robofang & Yahboom: The Mesh");
        assert_eq!(n.note_type.as_deref(), Some("note"));
        assert_eq!(n.permalink.as_deref(), Some("robotics/robofang-yahboom"));
        assert_eq!(n.tags, vec!["RoboFang", "Yahboom"]);
        assert!(n.body.starts_with("\nBody with"));
        assert!(!n.body.contains("permalink:"));
        assert!(n.warning.is_none());
        let fm: serde_json::Value = serde_json::from_str(&n.frontmatter_json).unwrap();
        assert_eq!(fm["type"], "note");
    }

    #[test]
    fn links_extracted_from_body() {
        let n = parse_note("a.md", MEMOPS);
        assert_eq!(n.links, vec!["Bumi MCP", "fleet"]);
    }

    #[test]
    fn no_frontmatter_gives_empty_json_and_whole_body() {
        let n = parse_note("a.md", "# Heading\n\ntext\n");
        assert_eq!(n.frontmatter_json, "{}");
        assert_eq!(n.body, "# Heading\n\ntext\n");
        assert_eq!(n.title, "Heading");
        assert!(n.tags.is_empty());
        assert!(n.warning.is_none());
    }

    #[test]
    fn tags_as_comma_string() {
        let n = parse_note("a.md", "---\ntags: \"one, #two ,, three\"\n---\nx\n");
        assert_eq!(n.tags, vec!["one", "two", "three"]);
    }

    #[test]
    fn tags_odd_shapes_do_not_panic() {
        let n = parse_note("a.md", "---\ntags: 5\n---\nx\n");
        assert_eq!(n.tags, vec!["5"]);
        let n = parse_note("a.md", "---\ntags: [a, {b: c}, 7, true]\n---\nx\n");
        assert_eq!(n.tags, vec!["a", "7", "true"]);
    }

    #[test]
    fn title_non_string_falls_back_to_heading() {
        let n = parse_note("a.md", "---\ntitle: [x]\n---\n\n# Real Title\n");
        assert_eq!(n.title, "Real Title");
    }

    #[test]
    fn title_falls_back_to_stem() {
        let n = parse_note("dir/My_Note.md", "just text\n");
        assert_eq!(n.title, "My_Note");
    }

    #[test]
    fn broken_yaml_keeps_whole_text_and_warns() {
        let text = "---\ntitle: [unclosed\n---\nbody\n";
        let n = parse_note("dir/x.md", text);
        assert_eq!(n.body, text);
        assert_eq!(n.frontmatter_json, "{}");
        assert_eq!(n.title, "x");
        assert!(n.warning.is_some());
    }

    #[test]
    fn frontmatter_that_is_not_a_mapping_warns() {
        let text = "---\n- a\n- b\n---\nbody\n";
        let n = parse_note("x.md", text);
        assert_eq!(n.body, text);
        assert!(n.warning.is_some());
    }

    #[test]
    fn unterminated_frontmatter_warns() {
        let text = "---\ntitle: x\nno end marker\n";
        let n = parse_note("x.md", text);
        assert_eq!(n.body, text);
        assert!(n.warning.is_some());
    }

    #[test]
    fn crlf_frontmatter_parses() {
        let n = parse_note("x.md", "---\r\ntitle: Win\r\ntags: [a]\r\n---\r\nbody\r\n");
        assert_eq!(n.title, "Win");
        assert_eq!(n.tags, vec!["a"]);
        assert_eq!(n.body, "body\r\n");
        assert!(n.warning.is_none());
    }

    #[test]
    fn a_rule_line_later_in_the_file_is_not_frontmatter() {
        let n = parse_note("x.md", "intro\n---\ntitle: nope\n---\n");
        assert_eq!(n.frontmatter_json, "{}");
        assert_eq!(n.title, "x");
    }

    #[test]
    fn decode_strips_bom() {
        let (text, lossy) = decode(b"\xEF\xBB\xBF---\ntitle: B\n---\n");
        assert!(!lossy);
        assert!(text.starts_with("---"));
    }

    #[test]
    fn decode_lossy_flags() {
        let (text, lossy) = decode(b"caf\xE9 latte");
        assert!(lossy);
        assert!(text.contains("caf"));
        assert!(text.contains("latte"));
    }
}
