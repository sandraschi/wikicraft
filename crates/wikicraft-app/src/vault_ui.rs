//! Vault spaces in the desktop window (Tier 5 V3): browse, search and read the notes of a
//! registered vault. Read-only: editing a vault from the window comes later; agents write
//! through the MCP tools. While the view is open this process may also watch the vault.

use eframe::egui::{self, RichText, ScrollArea};
use std::path::PathBuf;
use wikicraft_vault::{
    DirListing, NoteHit, NoteRecord, Registry, SearchType, VaultEntry, VaultIndex, VaultStatus,
    WatchHandle,
};

/// How many hits a search shows.
const SEARCH_LIMIT: usize = 200;

/// Labels painted by this view, for the menu tofu check (`menus::BODY_LABELS`).
pub const LABELS: &[&str] = &[
    "Vault",
    "Notizen",
    "Sync now",
    "Jetzt abgleichen",
    "read-only",
    "nur lesen",
    "Linked from",
    "Verlinkt von",
    "Links to",
    "Verlinkt auf",
    "Search notes...",
    "Notizen durchsuchen...",
    "No note open.",
    "Keine Notiz offen.",
];

pub struct VaultUi {
    registry_path: PathBuf,
    /// Start a file watcher for the open vault (the app does; tests do not).
    watch: bool,
    loaded: bool,
    vaults: Vec<VaultEntry>,
    current: Option<VaultEntry>,
    index: Option<VaultIndex>,
    _watcher: Option<WatchHandle>,
    error: Option<String>,
    folder: String,
    listing: DirListing,
    search: String,
    search_kind: String,
    hits: Option<Vec<NoteHit>>,
    note: Option<NoteRecord>,
    backlinks: Vec<String>,
    outgoing: Vec<String>,
    status: Option<VaultStatus>,
    flash: Option<String>,
}

fn empty_listing() -> DirListing {
    DirListing {
        folders: Vec::new(),
        notes: Vec::new(),
    }
}

impl VaultUi {
    /// For the app: nothing is opened until the view is first shown.
    pub fn new() -> Self {
        Self::blank(Registry::default_path(), true)
    }

    fn blank(registry_path: PathBuf, watch: bool) -> Self {
        Self {
            registry_path,
            watch,
            loaded: false,
            vaults: Vec::new(),
            current: None,
            index: None,
            _watcher: None,
            error: None,
            folder: String::new(),
            listing: empty_listing(),
            search: String::new(),
            search_kind: "text".to_string(),
            hits: None,
            note: None,
            backlinks: Vec::new(),
            outgoing: Vec::new(),
            status: None,
            flash: None,
        }
    }

    fn load(&mut self) {
        self.loaded = true;
        let reg = match Registry::load(&self.registry_path) {
            Ok(r) => r,
            Err(e) => {
                self.error = Some(e.to_string());
                return;
            }
        };
        self.vaults = reg.vaults.clone();
        match reg.get(None) {
            Ok(v) => {
                let name = v.name.clone();
                self.select(&name);
            }
            Err(_) => {
                self.error = Some(
                    "No vault is registered. Add one with: wikicraft-mcp vault add <name> <folder>"
                        .to_string(),
                );
            }
        }
    }

    /// Switch to the registered vault `name`.
    pub fn select(&mut self, name: &str) {
        self.index = None;
        self._watcher = None;
        self.note = None;
        self.hits = None;
        self.folder.clear();
        self.backlinks.clear();
        self.outgoing.clear();
        self.error = None;
        let reg = match Registry::load(&self.registry_path) {
            Ok(r) => r,
            Err(e) => {
                self.error = Some(e.to_string());
                return;
            }
        };
        let entry = match reg.get(Some(name)) {
            Ok(v) => v.clone(),
            Err(e) => {
                self.error = Some(e.to_string());
                return;
            }
        };
        let index_path = reg.index_path(&entry.name);
        let opened = VaultIndex::open(&index_path, &entry.root).and_then(|mut ix| {
            ix.ensure_scanned()?;
            Ok(ix)
        });
        match opened {
            Ok(ix) => self.index = Some(ix),
            Err(e) => {
                self.error = Some(e.to_string());
                self.current = Some(entry);
                return;
            }
        }
        if self.watch {
            // `None` means another process already watches this vault, which is fine.
            if let Ok(w) = wikicraft_vault::start_watcher(&index_path, &entry.root) {
                self._watcher = w;
            }
        }
        self.current = Some(entry);
        self.refresh();
    }

    fn refresh(&mut self) {
        let Some(ix) = self.index.as_ref() else {
            return;
        };
        match ix.list_dir(&self.folder) {
            Ok(l) => self.listing = l,
            Err(e) => self.error = Some(e.to_string()),
        }
        self.status = ix.status().ok();
    }

    pub fn vault_name(&self) -> Option<&str> {
        self.current.as_ref().map(|v| v.name.as_str())
    }
    pub fn read_only(&self) -> bool {
        self.current.as_ref().is_none_or(|v| v.read_only)
    }
    pub fn take_flash(&mut self) -> Option<String> {
        self.flash.take()
    }

    /// Go into the child folder `name` of the current folder.
    pub fn enter(&mut self, name: &str) {
        self.folder = if self.folder.is_empty() {
            name.to_string()
        } else {
            format!("{}/{name}", self.folder)
        };
        self.hits = None;
        self.refresh();
    }

    /// Go to the parent folder.
    pub fn up(&mut self) {
        self.folder = match self.folder.rsplit_once('/') {
            Some((parent, _)) => parent.to_string(),
            None => String::new(),
        };
        self.refresh();
    }

    /// Show the note at `path`, re-reading its file first so the view is never stale.
    pub fn open_note(&mut self, path: &str) {
        let Some(ix) = self.index.as_mut() else {
            return;
        };
        let loaded = ix
            .refresh_note(path)
            .and_then(|_| ix.get(path))
            .and_then(|n| Ok((n, ix.backlinks(path)?, ix.outgoing(path)?)));
        match loaded {
            Ok((n, back, out)) => {
                self.note = Some(n);
                self.backlinks = back;
                self.outgoing = out;
            }
            Err(e) => self.flash = Some(e.to_string()),
        }
        self.status = ix.status().ok();
    }

    /// Load the registry if needed, then open the note `identifier` names.
    pub fn open_identifier(&mut self, identifier: &str) {
        if !self.loaded {
            self.load();
        }
        self.follow_link(identifier);
    }

    /// Open the note a `[[wiki-link]]` names.
    pub fn follow_link(&mut self, target: &str) {
        let resolved = match self.index.as_ref() {
            Some(ix) => ix.resolve(target),
            None => return,
        };
        match resolved {
            Ok(path) => self.open_note(&path),
            Err(e) => self.flash = Some(e.to_string()),
        }
    }

    /// Search the vault; an empty text goes back to the folder listing.
    pub fn set_search(&mut self, text: &str, kind: &str) {
        self.search = text.to_string();
        self.search_kind = kind.to_string();
        let Some(ix) = self.index.as_ref() else {
            return;
        };
        if text.trim().is_empty() {
            self.hits = None;
            return;
        }
        let kind = SearchType::parse(kind).unwrap_or(SearchType::Text);
        match ix.search(text, kind, SEARCH_LIMIT, 0) {
            Ok(h) => self.hits = Some(h),
            Err(e) => self.flash = Some(e.to_string()),
        }
    }

    /// Reconcile the index with the files now.
    pub fn sync_now(&mut self) {
        let Some(ix) = self.index.as_mut() else {
            return;
        };
        match ix.reconcile() {
            Ok(r) => {
                self.error = None;
                self.flash = Some(format!(
                    "Synced: {} indexed, {} moved, {} removed, {} unchanged",
                    r.indexed, r.moved, r.removed, r.unchanged
                ));
            }
            Err(e) => self.error = Some(e.to_string()),
        }
        self.refresh();
    }
}

/// Inspection for tests: the window reads these fields directly.
#[cfg(test)]
impl VaultUi {
    /// Open the registry at `registry_path` now and select its default vault.
    pub fn with_registry(registry_path: PathBuf, watch: bool) -> Self {
        let mut ui = Self::blank(registry_path, watch);
        ui.load();
        ui
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    pub fn folder(&self) -> &str {
        &self.folder
    }
    pub fn listing(&self) -> &DirListing {
        &self.listing
    }
    pub fn status(&self) -> Option<&VaultStatus> {
        self.status.as_ref()
    }
    pub fn note(&self) -> Option<&NoteRecord> {
        self.note.as_ref()
    }
    pub fn backlinks(&self) -> &[String] {
        &self.backlinks
    }
    pub fn outgoing(&self) -> &[String] {
        &self.outgoing
    }
    pub fn hits(&self) -> Option<&[NoteHit]> {
        self.hits.as_deref()
    }
}

impl Default for VaultUi {
    fn default() -> Self {
        Self::new()
    }
}

/// One line-level piece of a note body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading(u8, String),
    Bullet(String),
    Code(String),
    Text(String),
    Blank,
}

/// Split a markdown body into the blocks this view paints.
pub fn blocks(body: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut code: Option<Vec<&str>> = None;
    for line in body.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            match code.take() {
                Some(lines) => out.push(Block::Code(lines.join("\n"))),
                None => code = Some(Vec::new()),
            }
            continue;
        }
        if let Some(lines) = code.as_mut() {
            lines.push(line);
            continue;
        }
        let level = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) && t[level..].starts_with(' ') {
            out.push(Block::Heading(level as u8, t[level..].trim().to_string()));
        } else if let Some(item) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            out.push(Block::Bullet(item.to_string()));
        } else if t.is_empty() {
            out.push(Block::Blank);
        } else {
            out.push(Block::Text(t.to_string()));
        }
    }
    if let Some(lines) = code {
        out.push(Block::Code(lines.join("\n")));
    }
    out
}

/// A run of text or a `[[target|label]]` link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Span {
    Text(String),
    Link { target: String, label: String },
}

pub fn inline(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let Some(end) = rest[start + 2..].find("]]") else {
            break;
        };
        if start > 0 {
            out.push(Span::Text(rest[..start].to_string()));
        }
        let raw = &rest[start + 2..start + 2 + end];
        let (target, label) = match raw.split_once('|') {
            Some((t, l)) => (t.trim(), l.trim()),
            None => (raw.trim(), raw.trim()),
        };
        out.push(Span::Link {
            target: target.to_string(),
            label: label.to_string(),
        });
        rest = &rest[start + 2 + end + 2..];
    }
    if !rest.is_empty() {
        out.push(Span::Text(rest.to_string()));
    }
    out
}

/// An RFC 3339 time from the index, as local `YYYY-MM-DD HH:MM`; anything else unchanged.
fn local_time(stamp: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(stamp)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| stamp.to_string())
}

fn tr<'a>(de: bool, g: &'a str, e: &'a str) -> &'a str {
    if de {
        g
    } else {
        e
    }
}

/// What a click in the view asked for; applied after painting.
enum Click {
    Enter(String),
    Up,
    Open(String),
    Follow(String),
    Select(String),
    Sync,
    Search,
}

impl VaultUi {
    /// Paint the vault view.
    pub fn show(&mut self, ui: &mut egui::Ui, de: bool) {
        if !self.loaded {
            self.load();
        }
        let mut click: Option<Click> = None;
        let accent = ui.visuals().hyperlink_color;

        ui.horizontal(|ui| {
            if self.vaults.len() > 1 {
                let current = self.vault_name().unwrap_or_default().to_string();
                egui::ComboBox::from_id_salt("vault_pick")
                    .selected_text(current.clone())
                    .show_ui(ui, |ui| {
                        for v in &self.vaults {
                            if ui.selectable_label(v.name == current, &v.name).clicked() {
                                click = Some(Click::Select(v.name.clone()));
                            }
                        }
                    });
            } else if let Some(name) = self.vault_name() {
                ui.label(RichText::new(name).strong());
            }
            if ui.button(tr(de, "Jetzt abgleichen", "Sync now")).clicked() {
                click = Some(Click::Sync);
            }
            if let Some(s) = &self.status {
                let when = s
                    .last_event
                    .as_deref()
                    .or(s.last_full_scan.as_deref())
                    .map(local_time)
                    .unwrap_or_default();
                ui.label(format!(
                    "{} {}, {} tags, {} links ({} open) | {}",
                    s.notes,
                    tr(de, "Notizen", "notes"),
                    s.tags,
                    s.links,
                    s.unresolved_links,
                    when
                ));
            }
            if self.current.is_some() && self.read_only() {
                ui.label(RichText::new(tr(de, "nur lesen", "read-only")).strong());
            }
        });

        if let Some(err) = &self.error {
            ui.label(
                RichText::new(err)
                    .strong()
                    .color(ui.visuals().error_fg_color),
            );
        }

        ui.horizontal(|ui| {
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text(tr(de, "Notizen durchsuchen...", "Search notes..."))
                    .desired_width(260.0),
            );
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                click = Some(Click::Search);
            }
            egui::ComboBox::from_id_salt("vault_search_kind")
                .selected_text(self.search_kind.clone())
                .show_ui(ui, |ui| {
                    for k in ["text", "title", "tag", "permalink"] {
                        if ui
                            .selectable_value(&mut self.search_kind, k.to_string(), k)
                            .clicked()
                        {
                            click = Some(Click::Search);
                        }
                    }
                });
        });
        ui.separator();

        let avail = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(300.0);
                ScrollArea::vertical()
                    .id_salt("vault_list")
                    .max_height(avail - 8.0)
                    .show(ui, |ui| {
                        if let Some(hits) = &self.hits {
                            ui.label(RichText::new(format!("{} hits", hits.len())).strong());
                            for h in hits {
                                let selected = self.note.as_ref().is_some_and(|n| n.path == h.path);
                                if ui.selectable_label(selected, &h.title).clicked() {
                                    click = Some(Click::Open(h.path.clone()));
                                }
                                ui.label(RichText::new(&h.snippet).small());
                            }
                            return;
                        }
                        let crumb = if self.folder.is_empty() {
                            "/".to_string()
                        } else {
                            format!("/{}", self.folder)
                        };
                        ui.label(RichText::new(crumb).strong());
                        if !self.folder.is_empty() && ui.button("..").clicked() {
                            click = Some(Click::Up);
                        }
                        for f in &self.listing.folders {
                            if ui
                                .selectable_label(false, RichText::new(format!("[{f}]")).strong())
                                .clicked()
                            {
                                click = Some(Click::Enter(f.clone()));
                            }
                        }
                        for n in &self.listing.notes {
                            let selected = self.note.as_ref().is_some_and(|c| c.path == n.path);
                            if ui.selectable_label(selected, &n.title).clicked() {
                                click = Some(Click::Open(n.path.clone()));
                            }
                        }
                    });
            });
            ui.separator();
            ui.vertical(|ui| {
                ScrollArea::vertical()
                    .id_salt("vault_note")
                    .max_height(avail - 8.0)
                    .show(ui, |ui| {
                        let Some(n) = &self.note else {
                            ui.label(tr(de, "Keine Notiz offen.", "No note open."));
                            return;
                        };
                        ui.heading(RichText::new(&n.title).strong());
                        ui.label(RichText::new(&n.path).small());
                        if !n.tags.is_empty() {
                            ui.label(format!("# {}", n.tags.join("  # ")));
                        }
                        if let Some(w) = &n.warning {
                            ui.label(RichText::new(w).color(ui.visuals().warn_fg_color));
                        }
                        ui.separator();
                        for b in blocks(&n.body) {
                            match b {
                                Block::Heading(level, text) => {
                                    let size = match level {
                                        1 => 22.0,
                                        2 => 18.0,
                                        _ => 15.0,
                                    };
                                    ui.label(RichText::new(text).size(size).strong());
                                }
                                Block::Bullet(text) => {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("-");
                                        paint_inline(ui, &text, accent, &mut click);
                                    });
                                }
                                Block::Code(text) => {
                                    egui::Frame::group(ui.style()).show(ui, |ui| {
                                        ui.label(RichText::new(text).monospace());
                                    });
                                }
                                Block::Text(text) => {
                                    ui.horizontal_wrapped(|ui| {
                                        paint_inline(ui, &text, accent, &mut click);
                                    });
                                }
                                Block::Blank => ui.add_space(6.0),
                            }
                        }
                        ui.separator();
                        link_list(
                            ui,
                            tr(de, "Verlinkt von", "Linked from"),
                            &self.backlinks,
                            &mut click,
                        );
                        link_list(
                            ui,
                            tr(de, "Verlinkt auf", "Links to"),
                            &self.outgoing,
                            &mut click,
                        );
                    });
            });
        });

        match click {
            Some(Click::Enter(f)) => self.enter(&f),
            Some(Click::Up) => self.up(),
            Some(Click::Open(p)) => self.open_note(&p),
            Some(Click::Follow(t)) => self.follow_link(&t),
            Some(Click::Select(v)) => self.select(&v),
            Some(Click::Sync) => self.sync_now(),
            Some(Click::Search) => {
                let (text, kind) = (self.search.clone(), self.search_kind.clone());
                self.set_search(&text, &kind);
            }
            None => {}
        }
    }
}

fn paint_inline(ui: &mut egui::Ui, text: &str, accent: egui::Color32, click: &mut Option<Click>) {
    for span in inline(text) {
        match span {
            Span::Text(t) => {
                ui.label(t);
            }
            Span::Link { target, label } => {
                if ui
                    .link(RichText::new(label).color(accent))
                    .on_hover_text(&target)
                    .clicked()
                {
                    *click = Some(Click::Follow(target));
                }
            }
        }
    }
}

fn link_list(ui: &mut egui::Ui, title: &str, paths: &[String], click: &mut Option<Click>) {
    if paths.is_empty() {
        return;
    }
    ui.label(RichText::new(title).strong());
    for p in paths {
        if ui.link(p).clicked() {
            *click = Some(Click::Open(p.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    /// A registry with one vault `notes` holding a small tree.
    fn fixture() -> (tempfile::TempDir, VaultUi) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vault");
        put(
            &root,
            "robotics/bumi.md",
            "---\ntitle: Bumi MCP\ntags: [Bumi, robot]\n---\n\n# Bumi MCP\n\nHumanoid gateway.\n",
        );
        put(
            &root,
            "robotics/mesh.md",
            "---\ntitle: The Mesh\ntags: [robot]\n---\nLinks [[Bumi MCP]] and [[Nowhere]].\n",
        );
        put(&root, "journal/2026-12-01.md", "# Day\n\nquiet\n");
        put(&root, "top.md", "# Top\n");
        let reg_path = dir.path().join("vaults.toml");
        let mut reg = wikicraft_vault::Registry::load(&reg_path).unwrap();
        reg.add("notes", &root, false).unwrap();
        reg.save().unwrap();
        let ui = VaultUi::with_registry(reg_path, false);
        (dir, ui)
    }

    #[test]
    fn opens_the_default_vault_and_lists_the_root() {
        let (_d, ui) = fixture();
        assert_eq!(ui.vault_name(), Some("notes"));
        assert!(ui.error().is_none(), "{:?}", ui.error());
        assert_eq!(ui.listing().folders, vec!["journal", "robotics"]);
        assert_eq!(ui.listing().notes.len(), 1);
        assert_eq!(ui.status().map(|s| s.notes), Some(4));
        assert!(ui.read_only());
    }

    #[test]
    fn folders_can_be_entered_and_left() {
        let (_d, mut ui) = fixture();
        ui.enter("robotics");
        assert_eq!(ui.folder(), "robotics");
        let titles: Vec<_> = ui
            .listing()
            .notes
            .iter()
            .map(|n| n.title.as_str())
            .collect();
        assert_eq!(titles, vec!["Bumi MCP", "The Mesh"]);
        ui.up();
        assert_eq!(ui.folder(), "");
        ui.up();
        assert_eq!(ui.folder(), "", "up at the root stays at the root");
    }

    #[test]
    fn opening_a_note_loads_body_tags_and_both_link_directions() {
        let (_d, mut ui) = fixture();
        ui.open_note("robotics/mesh.md");
        let n = ui.note().unwrap();
        assert_eq!(n.title, "The Mesh");
        assert_eq!(ui.outgoing(), ["robotics/bumi.md"]);
        ui.open_note("robotics/bumi.md");
        assert_eq!(ui.note().unwrap().tags, vec!["Bumi", "robot"]);
        assert_eq!(ui.backlinks(), ["robotics/mesh.md"]);
    }

    #[test]
    fn following_a_link_resolves_titles_and_reports_missing_targets() {
        let (_d, mut ui) = fixture();
        ui.follow_link("Bumi MCP");
        assert_eq!(ui.note().map(|n| n.path.as_str()), Some("robotics/bumi.md"));
        ui.follow_link("Nowhere");
        assert_eq!(
            ui.note().map(|n| n.path.as_str()),
            Some("robotics/bumi.md"),
            "a missing target keeps the current note"
        );
        assert!(ui.take_flash().unwrap().contains("Nowhere"));
    }

    #[test]
    fn search_by_text_and_by_tag() {
        let (_d, mut ui) = fixture();
        ui.set_search("humanoid", "text");
        assert_eq!(ui.hits().map(|h| h.len()), Some(1));
        ui.set_search("robot", "tag");
        assert_eq!(ui.hits().map(|h| h.len()), Some(2));
        ui.set_search("  ", "text");
        assert!(
            ui.hits().is_none(),
            "an empty search goes back to the folder list"
        );
    }

    #[test]
    fn sync_now_picks_up_a_file_written_outside() {
        let (d, mut ui) = fixture();
        put(&d.path().join("vault"), "new.md", "# Brand New\n");
        ui.sync_now();
        assert_eq!(ui.status().map(|s| s.notes), Some(5));
        assert!(ui.take_flash().unwrap().contains("1 indexed"));
        assert!(ui.listing().notes.iter().any(|n| n.title == "Brand New"));
    }

    #[test]
    fn an_edit_made_outside_shows_when_the_note_is_reopened() {
        let (d, mut ui) = fixture();
        ui.open_note("top.md");
        put(&d.path().join("vault"), "top.md", "# Top, edited\n");
        ui.open_note("top.md");
        assert_eq!(ui.note().unwrap().title, "Top, edited");
    }

    #[test]
    fn no_registry_or_a_missing_root_is_an_error_message_not_a_panic() {
        let dir = tempfile::tempdir().unwrap();
        let ui = VaultUi::with_registry(dir.path().join("vaults.toml"), false);
        assert!(ui.vault_name().is_none());
        assert!(ui.error().unwrap().contains("No vault"));

        let (d, mut ui) = fixture();
        std::fs::remove_dir_all(d.path().join("vault")).unwrap();
        ui.sync_now();
        assert!(ui.error().unwrap().contains("missing"));
    }

    #[test]
    fn sync_times_are_shown_in_local_time() {
        let utc = "2026-12-06T23:56:01.123+00:00";
        let expected = chrono::DateTime::parse_from_rfc3339(utc)
            .unwrap()
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string();
        assert_eq!(local_time(utc), expected);
        assert_eq!(local_time("not a time"), "not a time");
    }

    #[test]
    fn markdown_blocks_classify_lines() {
        let blocks = blocks("# H1\n## H2\n- item [[x]]\n\n```\ncode # not a heading\n```\ntext");
        assert_eq!(
            blocks,
            vec![
                Block::Heading(1, "H1".into()),
                Block::Heading(2, "H2".into()),
                Block::Bullet("item [[x]]".into()),
                Block::Blank,
                Block::Code("code # not a heading".into()),
                Block::Text("text".into()),
            ]
        );
    }

    #[test]
    fn inline_splits_wiki_links_with_labels() {
        assert_eq!(
            inline("see [[Bumi MCP|Bumi]] and [[x]]."),
            vec![
                Span::Text("see ".into()),
                Span::Link {
                    target: "Bumi MCP".into(),
                    label: "Bumi".into()
                },
                Span::Text(" and ".into()),
                Span::Link {
                    target: "x".into(),
                    label: "x".into()
                },
                Span::Text(".".into()),
            ]
        );
        assert_eq!(
            inline("broken [[link"),
            vec![Span::Text("broken [[link".into())]
        );
    }
}
