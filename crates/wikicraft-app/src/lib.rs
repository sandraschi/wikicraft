//! `wikicraft-app`: Native eframe/egui desktop studio for WikiCraft.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod docs_ui;
pub mod menus;
pub mod suite;
mod vault_ui;

use craft_biz::bus::Bus;
use craft_biz_ui::bookend::{self, Bar, Spec};
use craft_biz_ui::shell::{self, settings_path, UiSettings};
use craft_biz_ui::skins::{self, SkinId, SkinState};
use craft_biz_ui::theme::{self, Tone};
use craft_biz_ui::widgets;
use eframe::egui::{self, CornerRadius, RichText, ScrollArea, Stroke};
use std::path::{Path, PathBuf};
use wikicraft_core::{dispatch, extract_wiki_links, Command, Confinement, Ctx};
use wikicraft_store::{Adr, Page, PageSummary, SearchResult, Store, WikiStats};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WikiView {
    Pages,
    Adrs,
    Search,
    Graph,
    Documents,
    Due,
    Audit,
    /// A registered vault (memops notes), read-only in the window.
    Vault,
}

type View = WikiView;

pub struct WikiCraftApp {
    ctx: Ctx,
    _db_path: PathBuf,
    settings: UiSettings,
    settings_file: PathBuf,
    view: View,
    stats: WikiStats,
    pages_list: Vec<PageSummary>,
    page_filter: String,
    selected_page: Option<Page>,
    selected_page_backlinks: Vec<String>,
    adrs_list: Vec<Adr>,
    search_query: String,
    search_results: Vec<SearchResult>,
    status_msg: String,
    // Page editing state
    is_editing: bool,
    edit_title: String,
    edit_content: String,
    new_id: String,
    new_title: String,
    // Import drawer state
    show_import_bar: bool,
    custom_import_path: String,
    // GitHub Wiki drawer state
    show_gh_wiki_bar: bool,
    gh_wiki_repo: String,
    gh_wiki_status_info: Option<String>,
    // Static Site Export drawer state
    show_export_bar: bool,
    export_site_path: String,
    last_export_info: Option<String>,
    bar: Bar,
    /// Set by File > New Page: focus the new-page id field next frame.
    focus_new_page: bool,
    /// Shared craft skin (`%LOCALAPPDATA%\wikicraft\skin.json`). Only used
    /// while `appearance.skin_on` is set; otherwise the suite theme applies.
    skin: SkinState,
    appearance: Appearance,
    appearance_file: PathBuf,
    /// View > Skin > Skin Settings drawer (frame, backdrop, intensity).
    show_skin_bar: bool,
    docs: docs_ui::DocsUi,
    /// Opened on first use of View > Vault, not at start.
    vault: vault_ui::VaultUi,
    /// `--screenshot <png>`: render a few frames, save the window, close.
    shot: Option<shell::Shot>,
    /// On the suite shell: no own header row or status line (the shell has
    /// the rail, the search field, the menus and the status bar).
    suite: bool,
}

/// WikiCraft's own appearance choice, kept beside `ui.json`. Skins are
/// opt-in: with no file the window uses the suite theme as before.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Appearance {
    #[serde(default)]
    pub skin_on: bool,
}

impl Appearance {
    pub fn load(path: &Path) -> Option<Self> {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
    }

    pub fn save(&self, path: &Path) {
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, text);
        }
    }
}

/// Path of `appearance.json`, next to the settings file.
pub fn appearance_path(settings_file: &Path) -> PathBuf {
    settings_file.with_file_name("appearance.json")
}

/// Widget id of the page editor, so Insert can place text at its cursor.
const EDITOR_ID: &str = "wikicraft_edit_content";

impl WikiCraftApp {
    pub fn open(db_path: PathBuf) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let store = Store::open(&db_path)
            .map_err(|e| format!("Failed to open wiki database at {}: {e}", db_path.display()))?;
        let ctx = Ctx {
            store,
            confinement: Confinement(None),
            bus: Bus::new(Bus::default_root()),
            actor: std::env::var("USERNAME")
                .or_else(|_| std::env::var("USER"))
                .unwrap_or_else(|_| "desktop".to_string()),
        };
        Ok(Self::new(ctx, db_path))
    }

    pub fn open_default() -> Result<Self, String> {
        Self::open(default_db())
    }

    pub fn settings(&self) -> &UiSettings {
        &self.settings
    }

    pub fn view(&self) -> WikiView {
        self.view
    }

    /// Save a PNG of the window after a few frames and close it (`--screenshot`).
    pub fn snapshot_to(&mut self, path: PathBuf) {
        self.shot = Some(shell::Shot::new(path));
    }

    /// Open a note of the default vault in the Vault view (`--note`, for snapshots).
    pub fn open_vault_note(&mut self, identifier: &str) {
        self.view = View::Vault;
        self.vault.open_identifier(identifier);
    }

    pub fn set_view(&mut self, view: WikiView) {
        self.view = view;
    }

    pub fn stats(&self) -> &WikiStats {
        &self.stats
    }

    pub fn set_search(&mut self, query: &str) {
        if self.search_query != query {
            self.search_query.clear();
            self.search_query.push_str(query);
            if !query.trim().is_empty() {
                self.run_search();
            } else {
                self.search_results.clear();
            }
        }
    }

    pub fn render_embedded(&mut self, ui: &mut egui::Ui) {
        self.settings.dark = ui.visuals().dark_mode;
        self.render_body(ui, false);
    }

    fn new(ctx: Ctx, db_path: PathBuf) -> Self {
        let s_path = settings_path(&db_path);
        let settings = UiSettings::load(&s_path);
        let appearance_file = appearance_path(&s_path);
        let first_appearance = Appearance::load(&appearance_file);
        let mut skin = SkinState::load("wikicraft");
        if first_appearance.is_none() {
            // A reading app: animated backdrops start frozen until asked for.
            skin.animate_backdrop = false;
        }
        let appearance = first_appearance.unwrap_or_default();
        let default_export = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("wikicraft")
            .join("site")
            .to_string_lossy()
            .to_string();

        let mut app = Self {
            ctx,
            _db_path: db_path,
            settings,
            settings_file: s_path,
            view: View::Pages,
            stats: WikiStats {
                page_count: 0,
                adr_count: 0,
                link_count: 0,
            },
            pages_list: Vec::new(),
            page_filter: String::new(),
            selected_page: None,
            selected_page_backlinks: Vec::new(),
            adrs_list: Vec::new(),
            search_query: String::new(),
            search_results: Vec::new(),
            status_msg: "Ready".to_string(),
            is_editing: false,
            edit_title: String::new(),
            edit_content: String::new(),
            new_id: String::new(),
            new_title: String::new(),
            show_import_bar: false,
            custom_import_path: String::new(),
            show_gh_wiki_bar: false,
            gh_wiki_repo: "sandraschi/wikicraft".to_string(),
            gh_wiki_status_info: None,
            show_export_bar: false,
            export_site_path: default_export,
            last_export_info: None,
            bar: Bar::new(),
            focus_new_page: false,
            skin,
            appearance,
            appearance_file,
            show_skin_bar: false,
            docs: docs_ui::DocsUi::new(),
            vault: vault_ui::VaultUi::new(),
            shot: None,
            suite: false,
        };
        app.reload();
        if app.stats.page_count == 0 {
            app.seed_demo();
            app.load_page("company/handbook");
            app.status_msg =
                "Initialized starter Company Wiki (handbook, SOPs, policies, ADRs).".to_string();
        }
        app
    }

    fn reload(&mut self) {
        if let Ok(st) = self.ctx.store.stats() {
            self.stats = st;
        }
        if let Ok(pages) = self.ctx.store.list_pages() {
            self.pages_list = pages;
            if self.selected_page.is_none() && !self.pages_list.is_empty() {
                let preferred = self
                    .pages_list
                    .iter()
                    .find(|p| p.id == "company/handbook")
                    .or_else(|| self.pages_list.first());
                if let Some(first) = preferred {
                    let first_id = first.id.clone();
                    self.load_page(&first_id);
                }
            }
        }
        if let Ok(adrs) = self.ctx.store.list_adrs() {
            self.adrs_list = adrs;
        }
    }

    fn load_page(&mut self, id: &str) {
        if let Ok(p) = self.ctx.store.get_page(id) {
            self.edit_title = p.title.clone();
            self.edit_content = p.content.clone();
            self.is_editing = false;
            self.selected_page = Some(p);
            self.selected_page_backlinks = self.ctx.store.get_backlinks(id).unwrap_or_default();
        }
    }

    fn run_search(&mut self) {
        if self.search_query.trim().is_empty() {
            self.search_results.clear();
            return;
        }
        if let Ok(res) = self.ctx.store.search_pages(&self.search_query) {
            self.search_results = res;
        }
    }

    fn seed_demo(&mut self) {
        match dispatch(&Command::SeedDemo, &mut self.ctx) {
            Ok(res) => {
                let pages = res
                    .get("pages_created")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let adrs = res
                    .get("adrs_created")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                self.reload();
                self.status_msg = format!("Seeded {pages} pages and {adrs} ADRs successfully");
            }
            Err(e) => {
                self.status_msg = format!("Seed error: {e}");
            }
        }
    }

    fn import_path(&mut self, path: &Path, label: &str) {
        if !path.exists() {
            self.status_msg = format!("Directory not found: {}", path.display());
            return;
        }
        let cmd = Command::TreeImport {
            path: path.to_path_buf(),
        };
        match dispatch(&cmd, &mut self.ctx) {
            Ok(res) => {
                let count = res
                    .get("imported_pages")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let scanned = res
                    .get("scanned_files")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                self.reload();
                self.status_msg =
                    format!("Imported {count} pages ({scanned} scanned) from {label}");
            }
            Err(e) => {
                self.status_msg = format!("Import error: {e}");
            }
        }
    }

    fn create_page(&mut self) {
        let id = self.new_id.trim().to_string();
        let title = self.new_title.trim().to_string();
        if id.is_empty() || title.is_empty() {
            self.status_msg = "A new page needs an id and a title.".into();
            return;
        }
        let content = format!("# {title}\n\n");
        match dispatch(
            &Command::PageSave {
                id: id.clone(),
                title: title.clone(),
                content,
            },
            &mut self.ctx,
        ) {
            Ok(_) => {
                self.status_msg = format!("Saved page {id}.");
                self.new_id.clear();
                self.new_title.clear();
                self.reload();
                self.load_page(&id);
            }
            Err(e) => self.status_msg = format!("Failed to save page: {e}"),
        }
    }

    fn save_current_page(&mut self) {
        if let Some(ref p) = self.selected_page {
            let id = p.id.clone();
            let title = self.edit_title.trim().to_string();
            let content = self.edit_content.clone();

            let cmd = Command::PageSave {
                id: id.clone(),
                title: if title.is_empty() { id.clone() } else { title },
                content,
            };

            match dispatch(&cmd, &mut self.ctx) {
                Ok(_) => {
                    self.load_page(&id);
                    self.reload();
                    self.is_editing = false;
                    self.status_msg = format!("Saved page {id}");
                }
                Err(e) => {
                    self.status_msg = format!("Failed to save page: {e}");
                }
            }
        }
    }

    fn pull_gh_wiki(&mut self) {
        let repo = self.gh_wiki_repo.trim().to_string();
        if repo.is_empty() {
            self.status_msg =
                "Please enter a GitHub repository name (e.g. sandraschi/wikicraft)".to_string();
            return;
        }
        self.status_msg = format!("Pulling GitHub wiki for {repo}...");
        match dispatch(&Command::GhWikiPull { repo: repo.clone() }, &mut self.ctx) {
            Ok(res) => {
                let count = res
                    .get("imported_pages")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                self.reload();
                self.status_msg = format!("Successfully pulled {count} pages from {repo} wiki");
            }
            Err(e) => {
                self.status_msg = format!("GH Wiki Pull error: {e}");
            }
        }
    }

    fn push_gh_wiki(&mut self) {
        let repo = self.gh_wiki_repo.trim().to_string();
        if repo.is_empty() {
            self.status_msg =
                "Please enter a GitHub repository name (e.g. sandraschi/wikicraft)".to_string();
            return;
        }
        self.status_msg = format!("Exporting and pushing wiki for {repo}...");
        match dispatch(
            &Command::GhWikiPush {
                repo: repo.clone(),
                message: None,
            },
            &mut self.ctx,
        ) {
            Ok(res) => {
                let pushed = res.get("pushed").and_then(|v| v.as_bool()).unwrap_or(false);
                let count = res
                    .get("exported_pages")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let info = res.get("push_info").and_then(|v| v.as_str()).unwrap_or("");
                if pushed {
                    self.status_msg =
                        format!("Successfully pushed {count} pages to {repo} wiki ({info})");
                } else {
                    self.status_msg = format!("Exported {count} pages locally to wiki, but {info}");
                }
            }
            Err(e) => {
                self.status_msg = format!("GH Wiki Push error: {e}");
            }
        }
    }

    fn check_gh_wiki_status(&mut self) {
        let repo = self.gh_wiki_repo.trim().to_string();
        match dispatch(&Command::GhWikiStatus { repo }, &mut self.ctx) {
            Ok(res) => {
                let init = res
                    .get("initialized")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let last = res
                    .get("last_commit")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let url = res.get("remote_url").and_then(|v| v.as_str()).unwrap_or("");
                self.gh_wiki_status_info = Some(format!(
                    "Remote: {url} | Initialized: {init} | Last commit: {last}"
                ));
            }
            Err(e) => {
                self.gh_wiki_status_info = Some(format!("Status error: {e}"));
            }
        }
    }

    fn export_site(&mut self) {
        let path = PathBuf::from(&self.export_site_path);
        self.status_msg = format!("Exporting static HTML site to {}...", path.display());
        match dispatch(
            &Command::SiteExport {
                out_dir: path.clone(),
            },
            &mut self.ctx,
        ) {
            Ok(res) => {
                let pages = res
                    .get("exported_pages")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let adrs = res
                    .get("exported_adrs")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let idx = res.get("index_file").and_then(|v| v.as_str()).unwrap_or("");
                self.last_export_info = Some(format!(
                    "Exported {pages} pages, {adrs} ADRs to {}",
                    path.display()
                ));
                self.status_msg =
                    format!("Exported {pages} pages & {adrs} ADRs to HTML site ({idx})");
            }
            Err(e) => {
                self.status_msg = format!("Site Export error: {e}");
            }
        }
    }

    fn open_site_folder(&self) {
        let p = &self.export_site_path;
        let _ = std::process::Command::new("explorer").arg(p).spawn();
    }
}

/// The mcp-central-docs checkout, for the GitHub Wiki sync: `$WIKICRAFT_MCD_ROOT`, else a
/// sibling folder of the working directory. No machine-specific default: other users do not
/// have Sandra's drive layout.
fn locate_mcd_root() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = std::env::var_os("WIKICRAFT_MCD_ROOT")
        .map(PathBuf::from)
        .into_iter()
        .collect();
    candidates.push(PathBuf::from("../mcp-central-docs"));
    candidates.push(PathBuf::from("../../mcp-central-docs"));
    for c in &candidates {
        if c.is_dir() {
            return Some(c.clone());
        }
    }
    None
}

impl WikiCraftApp {
    fn paint_menu(&mut self, ui: &mut egui::Ui) {
        let docs = bookend::repo_docs(env!("CARGO_MANIFEST_DIR"));
        let lang_de = self.settings.lang != "en";
        let (file, view, middle) = menus::app_menus(&self.menu_state(), lang_de);
        let spec = Spec {
            name: "WikiCraft",
            version: env!("CARGO_PKG_VERSION"),
            description: "Local-first Markdown wiki with FTS5 search, ADRs, and GitHub Wiki sync.",
            repository: "https://github.com/sandraschi/wikicraft",
            docs: &docs,
            dark: if self.appearance.skin_on {
                !self.skin.palette().is_light
            } else {
                self.settings.dark
            },
            zoom: self.settings.zoom,
            lang_de,
            file,
            view,
            middle,
        };
        let change = self.bar.show(ui, &spec);
        if let Some(dark) = change.dark {
            self.settings.dark = dark;
            if self.appearance.skin_on {
                // The bar's Light/Dark switch maps to the light partner and back.
                let want_light = !dark;
                if want_light != self.skin.skin.is_light() {
                    self.skin.toggle_daylight();
                }
                self.skin.apply_to_ctx(ui.ctx());
            }
            let _ = self.settings.save(&self.settings_file);
        }
        if let Some(zoom) = change.zoom {
            self.settings.zoom = zoom;
        }
        if let Some(lang_de) = change.lang_de {
            self.settings.lang = if lang_de { "de" } else { "en" }.into();
            let _ = self.settings.save(&self.settings_file);
        }
        if let Some(id) = change.action {
            let ctx = ui.ctx().clone();
            self.apply_action(&ctx, &id);
        }
    }

    fn menu_state(&self) -> menus::MenuState {
        menus::MenuState {
            view: match self.view {
                View::Pages => 0,
                View::Adrs => 1,
                View::Search => 2,
                View::Graph => 3,
                View::Documents => 4,
                View::Due => 5,
                View::Audit => 6,
                View::Vault => 7,
            },
            has_page: self.selected_page.is_some(),
            editing: self.is_editing,
            import_drawer: self.show_import_bar,
            gh_drawer: self.show_gh_wiki_bar,
            export_drawer: self.show_export_bar,
            mcd_found: locate_mcd_root().is_some(),
            skin_on: self.appearance.skin_on,
            skin: SkinId::ALL
                .iter()
                .position(|s| *s == self.skin.skin)
                .unwrap_or(0),
            animate: self.skin.animate_backdrop,
            skin_drawer: self.show_skin_bar,
        }
    }

    /// Skins on or off. Off restores the suite theme in the current mode.
    fn set_skin_on(&mut self, ctx: &egui::Context, on: bool) {
        self.appearance.skin_on = on;
        self.appearance.save(&self.appearance_file);
        if on {
            self.skin.apply_to_ctx(ctx);
            self.settings.dark = !self.skin.palette().is_light;
            self.status_msg = format!("Skin: {}", self.skin.skin.label());
        } else {
            let dark = self.settings.dark;
            shell::set_dark(ctx, &mut self.settings, dark);
            self.status_msg = "Suite theme (skins off).".to_string();
        }
        let _ = self.settings.save(&self.settings_file);
    }

    fn select_skin(&mut self, ctx: &egui::Context, skin: SkinId) {
        self.skin.select(skin);
        if self.appearance.skin_on {
            self.skin.apply_to_ctx(ctx);
            self.settings.dark = !self.skin.palette().is_light;
            self.status_msg = format!("Skin: {}", skin.label());
        } else {
            self.set_skin_on(ctx, true);
        }
    }

    /// Colour tokens for the body: the skin's when skins are on in the
    /// standalone window, the suite theme otherwise (and always when embedded,
    /// where the host owns the look).
    fn body_tokens(&self, ctx: &egui::Context, standalone: bool) -> theme::Tokens {
        if standalone && self.appearance.skin_on {
            self.skin.palette().tokens()
        } else {
            theme::current(ctx)
        }
    }

    /// One entry point for menu items, the palette, and the top button row
    /// (Pattern 2: the buttons are accelerators for these same actions).
    fn apply_action(&mut self, ctx: &egui::Context, id: &str) {
        match id {
            "app.refresh" => {
                self.reload();
                self.status_msg = "Reloaded".to_string();
            }
            "view.pages" => self.view = View::Pages,
            "view.adrs" => self.view = View::Adrs,
            "view.search" => self.view = View::Search,
            "view.graph" => self.view = View::Graph,
            "view.documents" => self.view = View::Documents,
            "view.due" => self.view = View::Due,
            "view.audit" => self.view = View::Audit,
            "view.vault" => self.view = View::Vault,
            "file.import_docs" => {
                self.view = View::Documents;
                self.docs.request_import();
            }
            "cmd.docs_lock" => self.docs.lock_all(),
            "view.import_drawer" => self.show_import_bar = !self.show_import_bar,
            "view.gh_drawer" => self.show_gh_wiki_bar = !self.show_gh_wiki_bar,
            "view.export_drawer" => self.show_export_bar = !self.show_export_bar,
            "file.new_page" => {
                self.view = View::Pages;
                self.focus_new_page = true;
                self.status_msg = "Enter an id and a title, then press New page.".to_string();
            }
            "file.save_page" => self.save_current_page(),
            "file.import" => self.show_import_bar = true,
            "file.export" => self.show_export_bar = true,
            "file.open_site" => self.open_site_folder(),
            "insert.link" => self.insert_snippet(ctx, "[[page-id]]"),
            "insert.code" => self.insert_snippet(ctx, "\n```text\n\n```\n"),
            "insert.table" => self.insert_snippet(
                ctx,
                "\n| Column | Column |\n| ------ | ------ |\n| Value  | Value  |\n",
            ),
            "insert.heading" => self.insert_snippet(ctx, "\n## Heading\n"),
            "insert.adr" => self.create_adr(),
            "modify.edit" => {
                if self.selected_page.is_some() {
                    self.view = View::Pages;
                    self.is_editing = true;
                }
            }
            "modify.discard" => {
                if let Some(p) = &self.selected_page {
                    self.edit_title = p.title.clone();
                    self.edit_content = p.content.clone();
                }
                self.is_editing = false;
                self.status_msg = "Changes discarded.".to_string();
            }
            "modify.tidy" => {
                if self.is_editing {
                    self.edit_content = menus::tidy_markdown(&self.edit_content);
                    self.status_msg = "Markdown tidied (not saved yet).".to_string();
                }
            }
            "cmd.search" => {
                self.view = View::Search;
                self.run_search();
            }
            "cmd.seed" => self.seed_demo(),
            "cmd.gh_pull" => self.pull_gh_wiki(),
            "cmd.gh_push" => self.push_gh_wiki(),
            "cmd.gh_status" => {
                self.show_gh_wiki_bar = true;
                self.check_gh_wiki_status();
            }
            "cmd.export" => self.export_site(),
            "view.skin.on" => self.set_skin_on(ctx, true),
            "view.skin.off" => self.set_skin_on(ctx, false),
            "view.skin.next" => {
                let next = if self.appearance.skin_on {
                    self.skin.skin.next()
                } else {
                    self.skin.skin
                };
                self.select_skin(ctx, next);
            }
            "view.skin.daylight" => {
                if !self.appearance.skin_on {
                    self.set_skin_on(ctx, true);
                }
                self.skin.toggle_daylight();
                self.skin.apply_to_ctx(ctx);
                self.settings.dark = !self.skin.palette().is_light;
                let _ = self.settings.save(&self.settings_file);
            }
            "view.skin.animate" => {
                self.skin.animate_backdrop = !self.skin.animate_backdrop;
                self.skin.save();
            }
            "view.skin_drawer" => self.show_skin_bar = !self.show_skin_bar,
            other => {
                if let Some(i) = other
                    .strip_prefix("view.skin.id.")
                    .and_then(|n| n.parse::<usize>().ok())
                {
                    if let Some(skin) = SkinId::ALL.get(i) {
                        self.select_skin(ctx, *skin);
                    }
                    return;
                }
                if let Some(dir) = other.strip_prefix("cmd.mcd.") {
                    if let Some(mcd) = locate_mcd_root() {
                        let label = menus::MCD_SECTIONS
                            .iter()
                            .find(|(d, _, _)| *d == dir)
                            .map(|(_, en, _)| format!("MCD {en}"))
                            .unwrap_or_else(|| format!("MCD {dir}"));
                        self.import_path(&mcd.join(dir), &label);
                    }
                }
            }
        }
    }

    /// Insert at the editor cursor (end of text when there is no cursor).
    fn insert_snippet(&mut self, ctx: &egui::Context, snippet: &str) {
        if !self.is_editing {
            return;
        }
        let id = egui::Id::unique(EDITOR_ID);
        let mut state = egui::TextEdit::load_state(ctx, id);
        let at = state
            .as_ref()
            .and_then(|s| s.cursor.char_range())
            .map(|r| usize::from(r.primary.index))
            .unwrap_or_else(|| self.edit_content.chars().count());
        let (text, after) = menus::insert_at(&self.edit_content, at, snippet);
        self.edit_content = text;
        if let Some(s) = state.as_mut() {
            let c = egui::text::CCursor::new(after);
            s.cursor
                .set_char_range(Some(egui::text::CCursorRange::one(c)));
            s.clone().store(ctx, id);
        }
        ctx.memory_mut(|m| m.request_focus(id));
    }

    /// New proposed ADR with the next free number; shown in the ADR matrix.
    fn create_adr(&mut self) {
        let id = menus::next_adr_id(self.adrs_list.iter().map(|a| a.id.as_str()));
        let cmd = Command::AdrSave {
            id: id.clone(),
            title: "New decision".to_string(),
            status: "proposed".to_string(),
            context: String::new(),
            decision: String::new(),
            consequences: String::new(),
            superseded_by: None,
        };
        match dispatch(&cmd, &mut self.ctx) {
            Ok(_) => {
                self.reload();
                self.view = View::Adrs;
                self.status_msg = format!("Created {id} (proposed).");
            }
            Err(e) => self.status_msg = format!("Failed to create ADR: {e}"),
        }
    }
}

impl eframe::App for WikiCraftApp {
    /// This window has no central panel, so the clear colour is its background.
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.appearance.skin_on {
            // The skin owns the visuals while it is on, as in DevCraft.
            self.skin.apply_to_ctx(ui.ctx());
        }
        self.paint_menu(ui);
        if self.appearance.skin_on {
            self.render_skinned(ui);
        } else {
            self.render_body(ui, true);
        }
        if let Some(shot) = self.shot.as_mut() {
            shot.tick(ui.ctx());
        }
    }
}

/// Gap between the window edge and the skinned content card, where the
/// backdrop shows. Text never sits on the backdrop itself.
const SKIN_GUTTER: i8 = 14;

impl WikiCraftApp {
    /// Backdrop around one solid skin card that holds the whole body: the
    /// pages, editor and lists are always on the card fill, never on the
    /// (possibly animated) backdrop.
    fn render_skinned(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let palette = self.skin.palette();
        let animate = self.skin.animate_backdrop && self.skin.backdrop.animated();
        let time = if animate {
            ui.ctx().input(|i| i.time) as f32
        } else {
            skins::FROZEN_BACKDROP_TIME
        };
        let backdrop = self.skin.backdrop;
        let intensity = self.skin.backdrop_intensity;
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.shrink_clip_rect(rect);
            skins::paint_backdrop(ui, &palette, backdrop, time, 0.3, intensity);
            egui::Frame::new()
                .inner_margin(egui::Margin::same(SKIN_GUTTER))
                .show(ui, |ui| {
                    skins::skin_card(ui, &palette, |ui| {
                        ui.set_min_size(ui.available_size());
                        self.render_body(ui, true);
                    });
                });
        });
        if animate {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(120));
        }
    }
}

impl WikiCraftApp {
    fn render_body(&mut self, ui: &mut egui::Ui, standalone: bool) {
        let t = self.body_tokens(ui.ctx(), standalone);

        // Header bar (not on the suite shell, which has its own)
        if !self.suite {
            ui.horizontal_wrapped(|ui| {
            ui.heading(
                RichText::new("WikiCraft Studio")
                    .size(19.0)
                    .strong()
                    .color(t.accent),
            );
            ui.separator();

            if ui
                .selectable_label(self.view == View::Pages, "Pages")
                .clicked()
            {
                self.view = View::Pages;
            }
            if ui
                .selectable_label(self.view == View::Adrs, "ADR Matrix")
                .clicked()
            {
                self.view = View::Adrs;
            }
            if ui
                .selectable_label(self.view == View::Search, "Search")
                .clicked()
            {
                self.view = View::Search;
            }
            if ui
                .selectable_label(self.view == View::Graph, "Wiki Graph")
                .clicked()
            {
                self.view = View::Graph;
            }
            if ui
                .selectable_label(self.view == View::Documents, "Documents")
                .clicked()
            {
                self.view = View::Documents;
            }
            if ui
                .selectable_label(self.view == View::Due, "Due")
                .clicked()
            {
                self.view = View::Due;
            }
            if ui
                .selectable_label(self.view == View::Audit, "Audit")
                .clicked()
            {
                self.view = View::Audit;
            }
            if ui
                .selectable_label(self.view == View::Vault, "Vault")
                .clicked()
            {
                self.view = View::Vault;
            }

            ui.separator();

            let q_edit = ui.add(
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text("Quick FTS5 search...")
                    .desired_width(170.0),
            );
            if (q_edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                && !self.search_query.trim().is_empty()
            {
                self.run_search();
                self.view = View::Search;
            }

            let ctx = ui.ctx().clone();
            if ui.button("Refresh").on_hover_text("F5").clicked() {
                self.apply_action(&ctx, "app.refresh");
            }

            if ui
                .button("Seed Demo")
                .on_hover_text("Insert starter Company Handbook, SOPs, policies, and ADRs")
                .clicked()
            {
                self.apply_action(&ctx, "cmd.seed");
            }

            let import_text = if self.show_import_bar {
                "Ingest Docs [-]"
            } else {
                "Ingest Docs [+]"
            };
            if ui
                .button(import_text)
                .on_hover_text("Open MCD and directory import tools (View > Ingest Drawer)")
                .clicked()
            {
                self.apply_action(&ctx, "view.import_drawer");
            }

            let gh_text = if self.show_gh_wiki_bar {
                "GH Wiki [-]"
            } else {
                "GH Wiki [+]"
            };
            if ui
                .button(gh_text)
                .on_hover_text("Open GitHub Wiki synchronization drawer (View > GitHub Wiki Drawer)")
                .clicked()
            {
                self.apply_action(&ctx, "view.gh_drawer");
            }

            let site_text = if self.show_export_bar {
                "Export Site [-]"
            } else {
                "Export Site [+]"
            };
            if ui
                .button(site_text)
                .on_hover_text("Export wiki to standalone static HTML website, GitHub Pages ready (View > Export Drawer)")
                .clicked()
            {
                self.apply_action(&ctx, "view.export_drawer");
            }

            if standalone {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.appearance.skin_on {
                        // Accelerators for View > Skin (same actions).
                        let is_light = self.skin.palette().is_light;
                        if skins::theme_toggle_button(ui, is_light) {
                            self.apply_action(&ctx, "view.skin.daylight");
                        }
                        if ui
                            .button(format!("Skin: {}", self.skin.skin.short_label()))
                            .on_hover_text("Next skin (View > Skin)")
                            .clicked()
                        {
                            self.apply_action(&ctx, "view.skin.next");
                        }
                    } else {
                        let mode_icon = if self.settings.dark { "Light" } else { "Dark" };
                        if ui
                            .button(mode_icon)
                            .on_hover_text("Toggle High-Contrast Light/Dark mode")
                            .clicked()
                        {
                            let new_dark = !self.settings.dark;
                            shell::set_dark(ui.ctx(), &mut self.settings, new_dark);
                            let _ = self.settings.save(&self.settings_file);
                        }
                        if ui
                            .button("Skins")
                            .on_hover_text("Turn on craft skins (View > Skin)")
                            .clicked()
                        {
                            self.apply_action(&ctx, "view.skin.on");
                        }
                    }
                    ui.label(
                        RichText::new(format!("Actor: {}", self.ctx.actor)).color(t.text_weak),
                    );
                });
            }
        });
            ui.label(
            RichText::new(
                "Company Knowledge Base: handbook, policies, runbooks (SOPs = Standard Operating Procedures), and decisions - full-text FTS5 search, [[wiki-links]], and Markdown.",
            )
            .size(12.0)
            .color(t.text_weak),
        );
        }

        // Expandable Import Bar
        if self.show_import_bar {
            ui.add_space(4.0);
            egui::Frame::group(ui.style())
                .fill(t.sunken)
                .stroke(Stroke::new(1.0, t.border))
                .corner_radius(CornerRadius::same(6))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Ingest MCD Sections:").strong().color(t.text));

                        let mcd_opt = locate_mcd_root();
                        if let Some(ref mcd) = mcd_opt {
                            if ui
                                .button("Standards")
                                .on_hover_text(format!(
                                    "Import {}",
                                    mcd.join("standards").display()
                                ))
                                .clicked()
                            {
                                let path = mcd.join("standards");
                                self.import_path(&path, "MCD Standards");
                            }
                            if ui
                                .button("Patterns")
                                .on_hover_text(format!("Import {}", mcd.join("patterns").display()))
                                .clicked()
                            {
                                let path = mcd.join("patterns");
                                self.import_path(&path, "MCD Patterns");
                            }
                            if ui
                                .button("Operations")
                                .on_hover_text(format!(
                                    "Import {}",
                                    mcd.join("operations").display()
                                ))
                                .clicked()
                            {
                                let path = mcd.join("operations");
                                self.import_path(&path, "MCD Operations");
                            }
                            if ui
                                .button("Troubleshooting")
                                .on_hover_text(format!(
                                    "Import {}",
                                    mcd.join("troubleshooting").display()
                                ))
                                .clicked()
                            {
                                let path = mcd.join("troubleshooting");
                                self.import_path(&path, "MCD Troubleshooting");
                            }
                            if ui
                                .button("Architecture")
                                .on_hover_text(format!(
                                    "Import {}",
                                    mcd.join("architecture").display()
                                ))
                                .clicked()
                            {
                                let path = mcd.join("architecture");
                                self.import_path(&path, "MCD Architecture");
                            }
                        } else {
                            // Was a fixed light red, about 3:1 on the light drawer.
                            widgets::pill(
                                ui,
                                "MCD repository not found automatically.",
                                Tone::Danger,
                            );
                        }

                        ui.separator();
                        ui.label(RichText::new("Custom Folder:").color(t.text));
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut self.custom_import_path)
                                .hint_text("d:/path/to/markdown/folder")
                                .desired_width(220.0),
                        );
                        if (ui.button("Import Path").clicked()
                            || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                            && !self.custom_import_path.trim().is_empty()
                        {
                            let p = PathBuf::from(self.custom_import_path.trim());
                            self.import_path(&p, "Custom Folder");
                        }
                    });
                });
        }

        // Expandable GitHub Wiki Drawer
        if self.show_gh_wiki_bar {
            ui.add_space(4.0);
            egui::Frame::group(ui.style())
                .fill(t.sunken)
                .stroke(Stroke::new(1.0, t.border))
                .corner_radius(CornerRadius::same(6))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("GitHub Wiki Sync:").strong().color(t.text));
                        ui.label(RichText::new("Repo:").color(t.text_weak));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.gh_wiki_repo)
                                .hint_text("owner/repo or repo")
                                .desired_width(180.0),
                        );

                        if ui
                            .button("Pull Wiki")
                            .on_hover_text(
                                "Clone or pull the GitHub wiki repository and ingest its pages",
                            )
                            .clicked()
                        {
                            self.pull_gh_wiki();
                        }

                        if ui
                            .button("Push Wiki")
                            .on_hover_text(
                                "Export pages, generate _Sidebar.md navigation, and push to GitHub",
                            )
                            .clicked()
                        {
                            self.push_gh_wiki();
                        }

                        if ui
                            .button("Status")
                            .on_hover_text("Inspect local wiki clone state and last git commit")
                            .clicked()
                        {
                            self.check_gh_wiki_status();
                        }

                        if let Some(ref info) = self.gh_wiki_status_info {
                            ui.separator();
                            ui.label(RichText::new(info).color(t.accent));
                        }
                    });
                });
        }

        // Expandable Static Site Export Bar
        if self.show_export_bar {
            ui.add_space(4.0);
            egui::Frame::group(ui.style())
                .fill(t.sunken)
                .stroke(Stroke::new(1.0, t.border))
                .corner_radius(CornerRadius::same(6))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Export Static Site:").strong().color(t.text));
                        ui.label(RichText::new("Out Dir:").color(t.text_weak));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.export_site_path)
                                .hint_text("destination path")
                                .desired_width(260.0),
                        );

                        if ui
                            .button("Generate Static Site")
                            .on_hover_text(
                                "Build HTML files, WCAG 7:1 stylesheet, and client search script",
                            )
                            .clicked()
                        {
                            self.export_site();
                        }

                        if ui
                            .button("Open Folder")
                            .on_hover_text("Open export directory in file explorer")
                            .clicked()
                        {
                            self.open_site_folder();
                        }

                        if let Some(ref info) = self.last_export_info {
                            ui.separator();
                            ui.label(RichText::new(info).color(t.accent));
                        }
                    });
                });
        }

        ui.separator();

        // Skin settings drawer (View > Skin > Skin Settings): the shared card.
        if standalone && self.show_skin_bar {
            ui.add_space(4.0);
            let before = self.skin.skin;
            skins::skin_settings_card(ui, &mut self.skin);
            if self.skin.skin != before && !self.appearance.skin_on {
                // Picking a palette in the card turns skins on.
                let ctx = ui.ctx().clone();
                self.set_skin_on(&ctx, true);
            }
            if ui
                .button(if self.appearance.skin_on {
                    "Back to Suite Theme"
                } else {
                    "Use Skins"
                })
                .clicked()
            {
                let ctx = ui.ctx().clone();
                let on = !self.appearance.skin_on;
                self.set_skin_on(&ctx, on);
            }
            ui.separator();
        }

        let mut nav_to_page = None;
        let mut nav_to_doc = None;
        let docs_locked = self.docs.is_locked();

        // Main view switcher
        match self.view {
            View::Pages => {
                // A plain horizontal row is one line high, which left the page
                // tree and the reader a single row each; give them the window.
                let body_h = (ui.available_height() - 96.0).max(240.0);
                let body = egui::vec2(ui.available_width(), body_h);
                ui.allocate_ui_with_layout(body, egui::Layout::left_to_right(egui::Align::Min), |ui| {
                        // Left sidebar: Documentation Tree
                        ui.vertical(|ui| {
                            ui.set_width(280.0);
                            ui.horizontal_wrapped(|ui| {
                                let id_lbl = ui.label("New id");
                                let id_edit = ui
                                    .add(
                                        egui::TextEdit::singleline(&mut self.new_id)
                                            .hint_text("ops/runbook")
                                            .desired_width(90.0),
                                    )
                                    .labelled_by(id_lbl.id);
                                if self.focus_new_page {
                                    id_edit.request_focus();
                                    self.focus_new_page = false;
                                }
                                let title_lbl = ui.label("Title");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.new_title)
                                        .hint_text("Page title")
                                        .desired_width(110.0),
                                )
                                .labelled_by(title_lbl.id);
                                if ui.button("New page").clicked() {
                                    self.create_page();
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.heading(RichText::new("Documentation Tree").size(15.0).color(t.text));
                                ui.label(RichText::new(format!("({})", self.pages_list.len())).color(t.text_weak));
                            });

                            ui.add(
                                egui::TextEdit::singleline(&mut self.page_filter)
                                    .hint_text("Filter pages...")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.separator();

                            let filter_lower = self.page_filter.trim().to_lowercase();
                            let mut to_load = None;

                            ScrollArea::vertical()
                                .id_salt("page_list_scroll")
                                .show(ui, |ui| {
                                    for p in &self.pages_list {
                                        if !filter_lower.is_empty()
                                            && !p.title.to_lowercase().contains(&filter_lower)
                                            && !p.id.to_lowercase().contains(&filter_lower)
                                        {
                                            continue;
                                        }

                                        let is_sel = self
                                            .selected_page
                                            .as_ref()
                                            .map(|sp| sp.id == p.id)
                                            .unwrap_or(false);

                                        let label = format!("{} (v{})", p.title, p.version);
                                        if ui.selectable_label(is_sel, label).clicked() {
                                            to_load = Some(p.id.clone());
                                        }
                                    }
                                });

                            if let Some(id) = to_load {
                                self.load_page(&id);
                            }
                        });

                        ui.separator();

                        // Right pane: Detail / Viewer / Editor
                        ui.vertical(|ui| {
                            let page_info = self.selected_page.as_ref().map(|p| {
                                (p.id.clone(), p.title.clone(), p.content.clone(), p.version, p.updated_at.clone())
                            });

                            if let Some((page_id, page_title, page_content, page_version, page_updated_at)) = page_info {
                                ui.horizontal(|ui| {
                                    ui.heading(
                                        RichText::new(&page_title)
                                            .size(21.0)
                                            .strong()
                                            .color(t.text),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if self.is_editing {
                                                if ui.button("Save").clicked() {
                                                    self.save_current_page();
                                                }
                                                if ui.button("Cancel").clicked() {
                                                    self.is_editing = false;
                                                    self.edit_title = page_title.clone();
                                                    self.edit_content = page_content.clone();
                                                }
                                            } else if ui.button("Edit Page").clicked() {
                                                self.is_editing = true;
                                            }
                                        },
                                    );
                                });

                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(format!("ID: {page_id}")).color(t.text_weak));
                                    ui.separator();
                                    ui.label(RichText::new(format!("Version: {page_version}")).color(t.text_weak));
                                    ui.separator();
                                    ui.label(RichText::new(format!("Updated: {page_updated_at}")).color(t.text_weak));
                                });

                                ui.separator();

                                if self.is_editing {
                                    ui.label(RichText::new("Title:").strong().color(t.text));
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.edit_title)
                                            .desired_width(f32::INFINITY),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(RichText::new("Markdown Content:").strong().color(t.text));
                                    ScrollArea::vertical()
                                        .id_salt("page_edit_scroll")
                                        .show(ui, |ui| {
                                            ui.add(
                                                egui::TextEdit::multiline(&mut self.edit_content)
                                                    .id(egui::Id::unique(EDITOR_ID))
                                                    .font(egui::TextStyle::Monospace)
                                                    .desired_width(f32::INFINITY)
                                                    .desired_rows(22),
                                            );
                                        });
                                } else {
                                    ScrollArea::vertical()
                                        .id_salt("page_view_scroll")
                                        .show(ui, |ui| {
                                            let mut in_code_block = false;
                                            let mut code_lines = Vec::new();

                                            for line in page_content.lines() {
                                                let trimmed = line.trim();

                                                if trimmed.starts_with("```") {
                                                    if in_code_block {
                                                        // End of code block
                                                        let block_text = code_lines.join("\n");
                                                        egui::Frame::group(ui.style())
                                                            .fill(t.sunken)
                                                            .stroke(Stroke::new(1.0, t.border))
                                                            .corner_radius(CornerRadius::same(4))
                                                            .show(ui, |ui| {
                                                                ui.label(
                                                                    RichText::new(block_text)
                                                                        .monospace()
                                                                        .color(t.text),
                                                                );
                                                            });
                                                        code_lines.clear();
                                                        in_code_block = false;
                                                    } else {
                                                        in_code_block = true;
                                                    }
                                                    continue;
                                                }

                                                if in_code_block {
                                                    code_lines.push(line);
                                                    continue;
                                                }

                                                if trimmed.starts_with("# ") {
                                                    let h = trimmed.trim_start_matches("# ").trim();
                                                    ui.heading(
                                                        RichText::new(h)
                                                            .size(22.0)
                                                            .strong()
                                                            .color(t.text),
                                                    );
                                                } else if trimmed.starts_with("## ") {
                                                    let h = trimmed.trim_start_matches("## ").trim();
                                                    ui.heading(
                                                        RichText::new(h)
                                                            .size(18.0)
                                                            .strong()
                                                            .color(t.accent),
                                                    );
                                                } else if trimmed.starts_with("### ") {
                                                    let h = trimmed.trim_start_matches("### ").trim();
                                                    ui.label(
                                                        RichText::new(h)
                                                            .size(15.0)
                                                            .strong()
                                                            .color(t.text),
                                                    );
                                                } else if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
                                                    let item = &trimmed[2..];
                                                    ui.horizontal(|ui| {
                                                        ui.label(RichText::new("-").color(t.accent));
                                                        render_markdown_line(
                                                            ui,
                                                            item,
                                                            &t,
                                                            &mut nav_to_page,
                                                            &mut nav_to_doc,
                                                            docs_locked,
                                                        );
                                                    });
                                                } else if trimmed.is_empty() {
                                                    ui.add_space(6.0);
                                                } else {
                                                    ui.horizontal_wrapped(|ui| {
                                                        render_markdown_line(
                                                            ui,
                                                            trimmed,
                                                            &t,
                                                            &mut nav_to_page,
                                                            &mut nav_to_doc,
                                                            docs_locked,
                                                        );
                                                    });
                                                }
                                            }

                                            if in_code_block && !code_lines.is_empty() {
                                                let block_text = code_lines.join("\n");
                                                egui::Frame::group(ui.style())
                                                    .fill(t.sunken)
                                                    .stroke(Stroke::new(1.0, t.border))
                                                    .corner_radius(CornerRadius::same(4))
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            RichText::new(block_text)
                                                                .monospace()
                                                                .color(t.text),
                                                        );
                                                    });
                                            }
                                        });

                                    if !self.selected_page_backlinks.is_empty() {
                                        ui.separator();
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(RichText::new("Backlinks:").strong().color(t.text));
                                            for bl in &self.selected_page_backlinks {
                                                if ui.button(RichText::new(bl).color(t.accent)).clicked() {
                                                    nav_to_page = Some(bl.clone());
                                                }
                                            }
                                        });
                                    }
                                }
                            } else {
                                ui.centered_and_justified(|ui| {
                                    ui.label(
                                        RichText::new("Select a page from the left tree or click 'Seed Demo' to load initial content.")
                                            .color(t.text_weak),
                                    );
                                });
                            }
                        });
                    });
            }

            View::Adrs => {
                ui.heading(
                    RichText::new("Architecture Decision Records (ADRs)")
                        .size(19.0)
                        .strong()
                        .color(t.text),
                );
                ui.label(
                    RichText::new(
                        "Formal lifecycle records: proposed -> accepted/rejected -> superseded",
                    )
                    .color(t.text_weak),
                );
                ui.separator();

                ScrollArea::vertical().show(ui, |ui| {
                    egui::Grid::new("adr_grid")
                        .striped(true)
                        .spacing([24.0, 10.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("ID").strong().color(t.text));
                            ui.label(RichText::new("Title").strong().color(t.text));
                            ui.label(RichText::new("Status").strong().color(t.text));
                            ui.label(RichText::new("Decision").strong().color(t.text));
                            ui.label(RichText::new("Updated").strong().color(t.text));
                            ui.end_row();

                            for adr in &self.adrs_list {
                                ui.label(RichText::new(&adr.id).strong().color(t.text));
                                ui.label(RichText::new(&adr.title).color(t.text));

                                let tone = match adr.status.as_str() {
                                    "accepted" => Tone::Ok,
                                    "proposed" => Tone::Warn,
                                    "rejected" => Tone::Danger,
                                    "superseded" => Tone::Neutral,
                                    _ => Tone::Info,
                                };
                                if standalone {
                                    widgets::pill(ui, &adr.status, tone);
                                } else {
                                    let (fg, bg) = theme::tone_colors(tone, t.dark);
                                    egui::Frame::new()
                                        .fill(bg)
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(egui::Margin::symmetric(8, 2))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(&adr.status)
                                                    .size(12.0)
                                                    .strong()
                                                    .color(fg),
                                            );
                                        });
                                }

                                ui.label(RichText::new(&adr.decision).color(t.text));
                                ui.label(RichText::new(&adr.updated_at).color(t.text_weak));
                                ui.end_row();
                            }
                        });
                });
            }

            View::Search => {
                ui.heading(
                    RichText::new("Full-Text Documentation Search (SQLite FTS5)")
                        .size(19.0)
                        .strong()
                        .color(t.text),
                );
                ui.separator();

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Query:").strong().color(t.text));
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .hint_text("Enter keywords (e.g. SQLite, standard, ADR)...")
                            .desired_width(320.0),
                    );
                    if edit.changed() || ui.button("Search").clicked() {
                        self.run_search();
                    }
                });

                ui.add_space(8.0);
                ScrollArea::vertical()
                    .id_salt("search_scroll")
                    .show(ui, |ui| {
                        if self.search_results.is_empty() && !self.search_query.trim().is_empty() {
                            ui.label(
                                RichText::new("No matching documents found.").color(t.text_weak),
                            );
                        }

                        for r in &self.search_results {
                            egui::Frame::group(ui.style())
                                .fill(t.surface)
                                .stroke(Stroke::new(1.0, t.border))
                                .corner_radius(CornerRadius::same(6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&r.title)
                                                .strong()
                                                .size(16.0)
                                                .color(t.text),
                                        );
                                        ui.label(
                                            RichText::new(format!("({})", r.id)).color(t.text_weak),
                                        );

                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.button("Open Page ->").clicked() {
                                                    nav_to_page = Some(r.id.clone());
                                                }
                                            },
                                        );
                                    });
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(&r.snippet).italics().color(t.text));
                                });
                            ui.add_space(6.0);
                        }
                    });
            }

            View::Graph => {
                ui.heading(
                    RichText::new("Wiki-Link Topology & Backlink Graph")
                        .size(19.0)
                        .strong()
                        .color(t.text),
                );
                ui.separator();
                ui.label(
                    RichText::new(format!(
                        "Total tracked bidirectional links: {}",
                        self.stats.link_count
                    ))
                    .color(t.text_weak),
                );
                ui.add_space(8.0);

                ScrollArea::vertical()
                    .id_salt("graph_scroll")
                    .show(ui, |ui| {
                        for p in &self.pages_list {
                            let outgoing =
                                self.ctx.store.get_outgoing_links(&p.id).unwrap_or_default();
                            let backlinks = self.ctx.store.get_backlinks(&p.id).unwrap_or_default();

                            if !outgoing.is_empty() || !backlinks.is_empty() {
                                egui::Frame::group(ui.style())
                                    .fill(t.surface)
                                    .stroke(Stroke::new(1.0, t.border))
                                    .corner_radius(CornerRadius::same(6))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(&p.title)
                                                    .strong()
                                                    .size(15.0)
                                                    .color(t.text),
                                            );
                                            if ui.button("Jump ->").clicked() {
                                                nav_to_page = Some(p.id.clone());
                                            }
                                        });

                                        if !outgoing.is_empty() {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    RichText::new("Outgoing:").color(t.text_weak),
                                                );
                                                for out in &outgoing {
                                                    if ui
                                                        .button(RichText::new(out).color(t.accent))
                                                        .clicked()
                                                    {
                                                        nav_to_page = Some(out.clone());
                                                    }
                                                }
                                            });
                                        }

                                        if !backlinks.is_empty() {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    RichText::new("Backlinks:").color(t.text_weak),
                                                );
                                                for bl in &backlinks {
                                                    if ui
                                                        .button(
                                                            // accent_soft is a fill colour; as text it was unreadable.
                                                            RichText::new(bl).color(t.accent),
                                                        )
                                                        .clicked()
                                                    {
                                                        nav_to_page = Some(bl.clone());
                                                    }
                                                }
                                            });
                                        }
                                    });
                                ui.add_space(6.0);
                            }
                        }
                    });
            }
            View::Documents => {
                self.docs
                    .show(ui, docs_ui::DocsPane::Documents, self.settings.lang != "en")
            }
            View::Due => self
                .docs
                .show(ui, docs_ui::DocsPane::Due, self.settings.lang != "en"),
            View::Audit => self
                .docs
                .show(ui, docs_ui::DocsPane::Audit, self.settings.lang != "en"),
            View::Vault => self.vault.show(ui, self.settings.lang != "en"),
        }

        if let Some(target) = nav_to_page {
            self.load_page(&target);
            self.view = View::Pages;
        }
        if let Some(id) = nav_to_doc {
            self.docs.open_from_wiki(&id);
            self.view = View::Documents;
        }
        if self.docs.take_want_documents() {
            self.view = View::Documents;
        }
        if let Some(msg) = self.docs.take_flash() {
            self.status_msg = msg;
        }
        if let Some(msg) = self.vault.take_flash() {
            self.status_msg = msg;
        }

        // Bottom status bar (the suite shell shows it in its own)
        if self.suite {
            return;
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "Pages: {} | ADRs: {} | Links: {}",
                    self.stats.page_count, self.stats.adr_count, self.stats.link_count
                ))
                .color(t.text_weak),
            );
            ui.separator();
            ui.label(RichText::new(&self.status_msg).color(t.text));
        });
    }
}

fn render_markdown_line(
    ui: &mut egui::Ui,
    text: &str,
    t: &theme::Tokens,
    nav_to_page: &mut Option<String>,
    nav_to_doc: &mut Option<String>,
    docs_locked: bool,
) {
    let links = extract_wiki_links(text);
    if links.is_empty() {
        ui.label(RichText::new(text).color(t.text));
        return;
    }

    let mut remaining = text;
    while let Some(start) = remaining.find("[[") {
        let before = &remaining[..start];
        if !before.is_empty() {
            ui.label(RichText::new(before).color(t.text));
        }
        remaining = &remaining[start + 2..];
        if let Some(end) = remaining.find("]]") {
            let target_raw = &remaining[..end];
            let (target, display) = match target_raw.split_once('|') {
                Some((tgt, label)) => (tgt.trim(), label.trim()),
                None => (target_raw.trim(), target_raw.trim()),
            };

            if let Some(doc_id) = docs_ui::doc_link_id(target) {
                ui.horizontal(|ui| {
                    if docs_locked {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(10.0, 12.0), egui::Sense::hover());
                        let body = egui::Rect::from_min_size(
                            rect.min + egui::vec2(1.0, 4.0),
                            egui::vec2(8.0, 7.0),
                        );
                        ui.painter().rect_filled(body, 1.0, t.accent);
                        ui.painter().circle_stroke(
                            rect.min + egui::vec2(5.0, 4.0),
                            3.0,
                            egui::Stroke::new(1.0, t.accent),
                        );
                    }
                    if ui
                        .button(RichText::new(format!("doc {display}")).color(t.accent))
                        .clicked()
                    {
                        *nav_to_doc = Some(doc_id.to_string());
                    }
                });
            } else if ui
                .button(RichText::new(format!("-> {display}")).color(t.accent))
                .clicked()
            {
                *nav_to_page = Some(target.to_string());
            }

            remaining = &remaining[end + 2..];
        } else {
            break;
        }
    }

    if !remaining.is_empty() {
        ui.label(RichText::new(remaining).color(t.text));
    }
}

pub fn default_db() -> PathBuf {
    if let Ok(p) = std::env::var("WIKICRAFT_DB") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("wikicraft").join("wikicraft.db")
}
