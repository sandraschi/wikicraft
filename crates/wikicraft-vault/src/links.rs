//! Wiki-link extraction. Moved unchanged from `wikicraft-core`, which re-exports it.

/// Extract `[[target]]` or `[[target|label]]` links from markdown text.
pub fn extract_wiki_links(text: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut rest = text;

    while let Some(start) = rest.find("[[") {
        rest = &rest[start + 2..];
        if let Some(end) = rest.find("]]") {
            let target_raw = &rest[..end];
            let clean = match target_raw.split_once('|') {
                Some((target, _)) => target.trim(),
                None => target_raw.trim(),
            };
            if !clean.is_empty() && !links.contains(&clean.to_string()) {
                links.push(clean.to_string());
            }
            rest = &rest[end + 2..];
        } else {
            break;
        }
    }
    links
}
