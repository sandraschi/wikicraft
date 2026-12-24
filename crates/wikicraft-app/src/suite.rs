//! WikiCraft on the craft-biz-ui suite shell: the eight views sit in the
//! rail; menus, zoom, skins, language, the Help Center, the command palette,
//! the signals dock and the shared chat dock come from the shell, like in
//! every other back-office craft.
//!
//! The views themselves are drawn by [`WikiCraftApp`], the same code SMBCraft
//! embeds. `wikicraft --classic` still opens the earlier bookend window.

use crate::{menus, WikiCraftApp, WikiView};
use craft_biz::bus::Bus;
use craft_biz_ui::app::{AppMenus, Frame, NavEntry, SuiteApp, Wiring};
use craft_biz_ui::help::{AppInfo, Doc};
use craft_biz_ui::menu::{Item, Kind, Menu};
use craft_biz_ui::Tone;
use egui::Ui;
use serde_json::{json, Value};
use std::path::PathBuf;
use wikicraft_core::{dispatch, Command};

/// Rail order; a view's index is its place here.
pub const VIEWS: [WikiView; 8] = [
    WikiView::Pages,
    WikiView::Adrs,
    WikiView::Search,
    WikiView::Graph,
    WikiView::Documents,
    WikiView::Due,
    WikiView::Audit,
    WikiView::Vault,
];

/// Tools that only read; the chat runs them without asking.
const READ_ONLY: &[&str] = &[
    "wiki_status",
    "wiki_page_get",
    "wiki_page_list",
    "wiki_page_search",
    "wiki_page_backlinks",
    "wiki_adr_get",
    "wiki_adr_list",
    "wiki_gh_status",
    "wiki_vault_search",
];

/// Where each tool is done in the window (craft_biz_ui::coverage).
pub const COVERAGE: &[(&str, &str)] = &[
    ("wiki_status", "status bar"),
    ("wiki_page_save", "Pages: New page, editor, File > Save"),
    ("wiki_page_get", "Pages: page tree and reader"),
    ("wiki_page_list", "Pages: page tree"),
    ("wiki_page_delete", "Pages: Delete in the reader"),
    ("wiki_page_search", "Search view and the top search field"),
    ("wiki_page_backlinks", "Pages: backlinks under the reader"),
    ("wiki_adr_save", "Insert > ADR and the ADR view"),
    ("wiki_adr_get", "ADR view"),
    ("wiki_adr_list", "ADR view"),
    ("wiki_tree_import", "File > Import Folder (Ingest drawer)"),
    ("wiki_seed_demo", "Commands > Seed demo"),
    ("wiki_gh_pull", "Commands > GitHub Wiki > Pull"),
    ("wiki_gh_push", "Commands > GitHub Wiki > Push"),
    ("wiki_gh_status", "Commands > GitHub Wiki > Status"),
    ("wiki_site_export", "File > Export Static Site"),
    ("wiki_inbox_drain", "Signals dock: Drain"),
    (
        "wiki_vault_notes",
        "Vault view: note reader (writing is MCP only)",
    ),
    ("wiki_vault_search", "Vault view: search"),
    ("wiki_vault_nav", "Vault view: folders, backlinks, Sync now"),
];

fn index_of(view: WikiView) -> usize {
    VIEWS.iter().position(|v| *v == view).unwrap_or(0)
}

pub struct WikiSuite {
    app: WikiCraftApp,
    /// The view drawn last frame. A different view this frame means the user
    /// navigated in the shell; the same means the app may have moved itself
    /// (a wiki-link, a `[[doc:...]]` link) and the rail must follow.
    last_view: usize,
    last_search: String,
    /// Menu actions wait here for the next frame, which has the egui context.
    pending: Vec<String>,
}

impl WikiSuite {
    pub fn new(mut app: WikiCraftApp) -> WikiSuite {
        app.suite = true;
        let last_view = index_of(app.view);
        WikiSuite {
            app,
            last_view,
            last_search: String::new(),
            pending: Vec::new(),
        }
    }

    pub fn open(db: PathBuf) -> Result<WikiSuite, String> {
        WikiCraftApp::open(db).map(WikiSuite::new)
    }

    /// The app's own action ids that the shell provides itself.
    fn shell_owned(id: &str) -> bool {
        id == "app.refresh"
            || id == "file.save_page"
            || id.starts_with("view.skin")
            || matches!(
                id,
                "view.pages"
                    | "view.adrs"
                    | "view.search"
                    | "view.graph"
                    | "view.documents"
                    | "view.due"
                    | "view.audit"
                    | "view.vault"
            )
    }

    /// Drop the items the shell has itself, and the separators left over.
    fn prune(items: Vec<Item>) -> Vec<Item> {
        let mut out: Vec<Item> = Vec::new();
        for mut item in items {
            match &mut item.kind {
                Kind::Action(id) if Self::shell_owned(id) => continue,
                Kind::Submenu(sub) => {
                    *sub = Self::prune(std::mem::take(sub));
                    if sub.is_empty() {
                        continue;
                    }
                }
                Kind::Separator if out.last().is_none_or(|l| l.kind == Kind::Separator) => {
                    continue;
                }
                _ => {}
            }
            // The shell's own keys win (Ctrl+K palette, Ctrl+N, Ctrl+O...).
            item.shortcut = None;
            item.shortcut_text = None;
            out.push(item);
        }
        while out.last().is_some_and(|l| l.kind == Kind::Separator) {
            out.pop();
        }
        out
    }
}

/// Settings file of the window (zoom, theme, skin, language, layout).
pub fn settings_file() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("wikicraft").join("suite.json")
}

impl SuiteApp for WikiSuite {
    fn name(&self) -> &'static str {
        "WikiCraft"
    }

    fn id(&self) -> &'static str {
        "wikicraft"
    }

    fn tone(&self) -> Tone {
        Tone::Teal
    }

    fn version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    /// The wiki and vault tools. Document-space tools stay stdio-only by
    /// design (agent access is off by default and audited there).
    fn tools(&self) -> Vec<Value> {
        wikicraft_core::tools()
            .into_iter()
            .map(|mut t| {
                let name = t["name"].as_str().unwrap_or_default().to_string();
                if READ_ONLY.contains(&name.as_str()) {
                    t["annotations"] = json!({ "readOnlyHint": true });
                }
                t
            })
            .collect()
    }

    fn call(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        let name = craft_biz::mcp::normalize_tool_name(tool);
        let cmd = Command::from_tool(&name, args)?;
        let out = dispatch(&cmd, &mut self.app.ctx);
        self.app.reload();
        out
    }

    fn reload(&mut self) -> Result<(), String> {
        self.app.reload();
        Ok(())
    }

    fn nav(&self, f: &Frame) -> Vec<NavEntry> {
        let s = self.app.stats();
        vec![
            NavEntry::new("P", f.t("Seiten", "Pages"))
                .view(0)
                .group(f.t("Wiki", "Wiki"))
                .badge(s.page_count, Tone::Neutral),
            NavEntry::new("A", f.t("Entscheidungen", "Decisions"))
                .view(1)
                .badge(s.adr_count, Tone::Neutral),
            NavEntry::new("S", f.t("Suche", "Search")).view(2),
            NavEntry::new("G", f.t("Graph", "Graph")).view(3),
            NavEntry::new("D", f.t("Dokumente", "Documents"))
                .view(4)
                .group(f.t("Dokumentenablage", "Document spaces")),
            NavEntry::new("F", f.t("Fällig", "Due")).view(5),
            NavEntry::new("L", f.t("Protokoll", "Audit log")).view(6),
            NavEntry::new("N", f.t("Notizen", "Vault"))
                .view(7)
                .group(f.t("Notizen", "Notes")),
        ]
    }

    fn view(&mut self, ui: &mut Ui, view: usize, f: &mut Frame) {
        if view != self.last_view {
            self.app.view = VIEWS.get(view).copied().unwrap_or(WikiView::Pages);
        }
        self.app.settings.dark = f.dark;
        self.app.settings.lang = if f.lang_de { "de" } else { "en" }.into();
        if f.search != self.last_search {
            self.last_search.clone_from(&f.search);
            self.app.set_search(&f.search);
            if !f.search.trim().is_empty() {
                self.app.view = WikiView::Search;
            }
        }
        let ctx = ui.ctx().clone();
        for id in std::mem::take(&mut self.pending) {
            self.app.apply_action(&ctx, &id);
        }
        self.app.render_body(ui, false);
        // The app moves itself (wiki-links, document links); keep the rail in step.
        let now = index_of(self.app.view);
        if now != view {
            f.goto(now);
        }
        self.last_view = now;
    }

    fn bus(&self) -> &Bus {
        &self.app.ctx.bus
    }

    fn wiring(&self) -> Wiring {
        (
            vec![(
                "company.handbook",
                "SetupCraft: the company handbook (acknowledged, not yet imported)",
            )],
            vec![(
                "adr.accepted",
                "fleet: an architecture decision was accepted",
            )],
        )
    }

    fn drain_tool(&self) -> Option<&'static str> {
        Some("wiki_inbox_drain")
    }

    fn status_info(&self) -> String {
        let s = self.app.stats();
        format!(
            "pages {} | ADRs {} | links {} | {}",
            s.page_count, s.adr_count, s.link_count, self.app.status_msg
        )
    }

    fn select(&mut self, key: &str) {
        // `--select <identifier>`: a vault note, as `--note` did.
        self.app.open_vault_note(key);
        self.last_view = usize::MAX;
    }

    fn smoke_tool(&self) -> &'static str {
        "wiki_status"
    }

    fn menus(&self, f: &Frame) -> AppMenus {
        let (file, view, middle) = menus::app_menus(&self.app.menu_state(), f.lang_de);
        AppMenus {
            file_new: Self::prune(file),
            window: Self::prune(view),
            middle: middle
                .into_iter()
                .map(|m| Menu {
                    items: Self::prune(m.items),
                    ..m
                })
                .filter(|m| !m.items.is_empty())
                .collect(),
            ..AppMenus::default()
        }
    }

    fn menu_action(&mut self, id: &str, _f: &mut Frame) {
        self.pending.push(id.to_string());
    }

    fn save(&mut self) -> Result<String, String> {
        if self.app.is_editing {
            self.app.save_current_page();
            Ok(self.app.status_msg.clone())
        } else {
            Ok("Nothing to save: pages are stored when you save the editor.".into())
        }
    }

    fn close(&mut self) {
        self.app.is_editing = false;
        self.app.view = WikiView::Pages;
    }

    fn copy_text(&self, _view: usize) -> Option<String> {
        self.app.selected_page.as_ref().map(|p| p.content.clone())
    }

    fn info(&self) -> AppInfo {
        AppInfo {
            name: self.name().into(),
            version: self.version().into(),
            license: "MIT OR Apache-2.0".into(),
            description:
                "Local-first company wiki: Markdown pages with wiki-links and full-text search, decision records, encrypted document spaces with OCR and due dates, and vault spaces over a folder of notes."
                    .into(),
            repository: "https://github.com/sandraschi/wikicraft".into(),
            ..AppInfo::default()
        }
    }

    fn help_md(&self) -> Option<&'static str> {
        Some(include_str!("../../../HELP.md"))
    }

    fn docs(&self) -> Vec<Doc> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        vec![
            Doc::embedded(
                "README",
                root.join("README.md"),
                include_str!("../../../README.md"),
            ),
            Doc::embedded(
                "HELP",
                root.join("HELP.md"),
                include_str!("../../../HELP.md"),
            ),
            Doc::embedded(
                "PRD",
                root.join("docs/PRD.md"),
                include_str!("../../../docs/PRD.md"),
            ),
            Doc::embedded(
                "Tools",
                root.join("docs/TOOLS.md"),
                include_str!("../../../docs/TOOLS.md"),
            ),
            Doc::embedded(
                "Tiered plan",
                root.join("docs/TIERED_PLAN.md"),
                include_str!("../../../docs/TIERED_PLAN.md"),
            ),
            Doc::embedded(
                "Changelog",
                root.join("CHANGELOG.md"),
                include_str!("../../../CHANGELOG.md"),
            ),
        ]
    }

    /// Shared chat dock (Window > Chat, Ctrl+J) over the wiki and vault tools.
    fn chat(&self) -> bool {
        true
    }

    /// What is open, so the chat can answer about "this page".
    fn chat_selection(&mut self, view: usize) -> Option<Value> {
        let name = format!("{:?}", VIEWS.get(view).copied().unwrap_or(WikiView::Pages));
        Some(match &self.app.selected_page {
            Some(p) if view == 0 => json!({
                "view": name,
                "page_id": p.id,
                "page_title": p.title,
                "editing": self.app.is_editing,
            }),
            _ => json!({ "view": name }),
        })
    }

    /// Vault tools carry several actions each; only the reading ones run
    /// without a confirm card.
    fn chat_call_reads_only(&self, tool: &str, args: &Value) -> Option<bool> {
        let op = wikicraft_core::vault_tools::unwrap_op(args);
        let operation = op.get("operation").and_then(Value::as_str).unwrap_or("");
        match craft_biz::mcp::normalize_tool_name(tool).as_str() {
            "wiki_vault_notes" => Some(operation == "read"),
            "wiki_vault_nav" => Some(operation != "sync"),
            _ => None,
        }
    }

    fn chat_confirm_note(&self, tool: &str, _args: &Value) -> Option<String> {
        match craft_biz::mcp::normalize_tool_name(tool).as_str() {
            "wiki_page_delete" => Some("Deletes the page. There is no page history yet.".into()),
            "wiki_gh_push" => Some("Pushes the wiki to GitHub, where others can read it.".into()),
            "wiki_vault_notes" => Some("Changes a note file in the vault folder.".into()),
            _ => None,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use craft_biz_ui::app::Shell;

    fn suite() -> (tempfile::TempDir, WikiSuite) {
        let dir = tempfile::tempdir().unwrap();
        let s = WikiSuite::open(dir.path().join("wiki.db")).unwrap();
        (dir, s)
    }

    #[test]
    fn every_tool_has_a_place_in_the_window() {
        let (_dir, s) = suite();
        craft_biz_ui::coverage::check(&s.tools(), COVERAGE).unwrap();
    }

    #[test]
    fn readers_are_marked_and_writers_are_not() {
        let (_dir, s) = suite();
        let hint = |name: &str| {
            s.tools()
                .iter()
                .find(|t| t["name"] == name)
                .map(|t| t["annotations"]["readOnlyHint"] == json!(true))
        };
        assert_eq!(hint("wiki_page_search"), Some(true));
        assert_eq!(hint("wiki_page_delete"), Some(false));
        assert_eq!(hint("wiki_gh_push"), Some(false));
        let notes =
            |op: &str| s.chat_call_reads_only("wiki_vault_notes", &json!({"operation": op}));
        assert_eq!(notes("read"), Some(true));
        assert_eq!(notes("write"), Some(false));
        assert_eq!(
            s.chat_call_reads_only("wiki_vault_nav", &json!({"op": {"operation": "sync"}})),
            Some(false)
        );
    }

    #[test]
    fn the_shell_has_the_views_but_not_the_apps_own_chrome() {
        let (_dir, s) = suite();
        let f = Frame::idle();
        assert_eq!(s.nav(&f).len(), VIEWS.len());
        let m = s.menus(&f);
        let ids = |items: &[Item]| -> Vec<String> {
            items
                .iter()
                .filter_map(|i| match &i.kind {
                    Kind::Action(id) => Some(id.clone()),
                    _ => None,
                })
                .collect()
        };
        let file = ids(&m.file_new);
        assert!(file.contains(&"file.new_page".to_string()), "{file:?}");
        assert!(
            !file.contains(&"file.save_page".to_string()),
            "File > Save is the shell's"
        );
        let window = ids(&m.window);
        assert!(
            window.contains(&"view.import_drawer".to_string()),
            "{window:?}"
        );
        assert!(
            window.iter().all(|i| !WikiSuite::shell_owned(i)),
            "{window:?}"
        );
    }

    #[test]
    fn shell_smoke_passes_menu_parity_and_glyph_checks() {
        let (_dir, s) = suite();
        let mut sh = Shell::new(s, None);
        let v = sh.smoke().unwrap();
        assert_eq!(v["app"], "wikicraft");
    }

    #[test]
    fn a_tool_call_from_the_palette_or_chat_reaches_the_store() {
        let (_dir, mut s) = suite();
        let before = s.app.stats().page_count;
        s.call(
            "wiki_page_save",
            &json!({"id": "mock/page", "title": "Mock page", "content": "See [[company/handbook]]."}),
        )
        .unwrap();
        assert_eq!(s.app.stats().page_count, before + 1);
        assert!(s.call("wiki_nope", &json!({})).is_err());
    }
}
