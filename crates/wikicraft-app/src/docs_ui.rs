//! Document spaces in the desktop window (Tier 7 D4).
//!
//! The decrypted space stays in this struct and is dropped on lock. Page
//! images are textures in memory. Nothing here writes a plaintext document
//! to disk; export stays on the CLI.

use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui::{self, Color32, RichText, ScrollArea, Sense, Vec2};
use wikicraft_docs::dates::{self, Anchor, Notice};
use wikicraft_docs::scanner::{self, AreaMm, ScanRequest, PRESCAN_DPI};
use wikicraft_docs::{
    is_document_space, DocDates, DocSpace, DocumentSummary, DueItem, KdfCost, MetaUpdate,
    NewDocument, Rules, SecretString, SpaceInfo,
};

/// The app locks a space that has been idle this long (design section 10).
const IDLE_LOCK: Duration = Duration::from_secs(10 * 60);

/// Scans and PDF pages sit on this grey, never on a skin colour (design 9.2).
const PAPER_FRAME: Color32 = Color32::from_rgb(128, 128, 128);

const AREA_PRESETS: &[(&str, &str)] = &[
    ("A4", "a4"),
    ("A5", "a5"),
    ("Letter", "letter"),
    ("ID card", "id"),
    ("Receipt", "receipt"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DocsPane {
    Documents,
    Due,
    Audit,
}

/// Which view was last filled from the unlocked space. Filling touches the
/// idle clock, so a pane is loaded once until the user refreshes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Loaded {
    List,
    Due,
    Audit,
}

pub struct DocsUi {
    spaces: Vec<(String, PathBuf)>,
    picked: usize,
    space: Option<DocSpace>,
    member: String,
    passphrase: String,
    passphrase_again: String,
    new_name: String,
    new_member: String,
    recovery_text: Option<String>,
    recovery_html: Option<String>,
    recovery_path: String,
    docs: Vec<DocumentSummary>,
    search: String,
    search_ids: Option<Vec<String>>,
    inbox_only: bool,
    filter_type: String,
    filter_owner: String,
    filter_issuer: String,
    filter_tag: String,
    filter_year: String,
    open_id: Option<String>,
    pages: Vec<egui::TextureHandle>,
    zoom: f32,
    text: String,
    text_source: String,
    title: String,
    doc_type: String,
    owner: String,
    issuer: String,
    notes: String,
    tags: String,
    doc_date: String,
    valid_from: String,
    expires_on: String,
    renew_on: String,
    notice: String,
    anchor: String,
    retain_until: String,
    retain_manual: bool,
    related: Vec<DocumentSummary>,
    link_id: String,
    due: Vec<DueItem>,
    audit: Vec<String>,
    import_path: String,
    focus_import: bool,
    scanners: Vec<(String, String)>,
    page_images: Vec<egui::ColorImage>,
    want_documents: bool,
    scanner_ix: usize,
    area_preset: usize,
    drag_area: Option<AreaMm>,
    prescan: Option<egui::TextureHandle>,
    prescan_px: [f32; 2],
    drag_from: Option<Vec2>,
    loaded: Option<Loaded>,
    type_names: Vec<String>,
    flash: Option<String>,
    /// Agent level and whether the key is remembered (read once per unlock).
    agent_state: Option<(wikicraft_docs::AgentLevel, bool)>,
}

impl DocsUi {
    pub fn new() -> Self {
        let types = Rules::built_in()
            .map(|r| r.types.into_iter().map(|t| t.name).collect())
            .unwrap_or_default();
        Self {
            spaces: Vec::new(),
            picked: 0,
            space: None,
            member: String::new(),
            passphrase: String::new(),
            passphrase_again: String::new(),
            new_name: "Household".to_string(),
            new_member: std::env::var("USERNAME")
                .or_else(|_| std::env::var("USER"))
                .unwrap_or_else(|_| "Owner".to_string()),
            recovery_text: None,
            recovery_html: None,
            recovery_path: String::new(),
            docs: Vec::new(),
            search: String::new(),
            search_ids: None,
            inbox_only: false,
            filter_type: String::new(),
            filter_owner: String::new(),
            filter_issuer: String::new(),
            filter_tag: String::new(),
            filter_year: String::new(),
            open_id: None,
            pages: Vec::new(),
            zoom: 1.0,
            text: String::new(),
            text_source: String::new(),
            title: String::new(),
            doc_type: String::new(),
            owner: String::new(),
            issuer: String::new(),
            notes: String::new(),
            tags: String::new(),
            doc_date: String::new(),
            valid_from: String::new(),
            expires_on: String::new(),
            renew_on: String::new(),
            notice: String::new(),
            anchor: String::new(),
            retain_until: String::new(),
            retain_manual: false,
            related: Vec::new(),
            link_id: String::new(),
            due: Vec::new(),
            audit: Vec::new(),
            import_path: String::new(),
            focus_import: false,
            scanners: Vec::new(),
            page_images: Vec::new(),
            want_documents: false,
            scanner_ix: 0,
            area_preset: 0,
            drag_area: None,
            prescan: None,
            prescan_px: [0.0, 0.0],
            drag_from: None,
            loaded: None,
            type_names: types,
            flash: None,
            agent_state: None,
        }
    }

    pub fn is_locked(&self) -> bool {
        self.space.is_none()
    }

    /// `[[doc:<id>]]` from a wiki page. A locked space only opens the lock screen.
    pub fn open_from_wiki(&mut self, id: &str) {
        self.open_id = Some(id.to_string());
        if self.space.is_some() {
            self.load_open();
        }
    }

    pub fn request_import(&mut self) {
        self.focus_import = true;
    }

    pub fn lock_all(&mut self) {
        self.lock_now("Document spaces locked.");
    }

    pub fn take_flash(&mut self) -> Option<String> {
        self.flash.take()
    }

    /// Set when a Due-board row should open in the document viewer.
    pub fn take_want_documents(&mut self) -> bool {
        let want = self.want_documents;
        self.want_documents = false;
        want
    }

    pub fn show(&mut self, ui: &mut egui::Ui, pane: DocsPane, de: bool) {
        self.idle_lock();
        if self.space.is_none() {
            self.lock_screen(ui, de);
            return;
        }
        match pane {
            DocsPane::Documents => self.documents(ui, de),
            DocsPane::Due => self.due_board(ui, de),
            DocsPane::Audit => self.audit_log(ui, de),
        }
    }

    fn note(&mut self, msg: impl Into<String>) {
        self.flash = Some(msg.into());
    }

    fn idle_lock(&mut self) {
        let idle = self.space.as_ref().map(|s| s.idle_for());
        if idle.is_some_and(|d| d >= IDLE_LOCK) {
            self.lock_now("Locked after 10 minutes idle.");
        }
    }

    fn lock_now(&mut self, msg: &str) {
        if let Some(space) = self.space.take() {
            if let Err(e) = space.lock() {
                self.note(format!("Lock failed: {e}. The last saved copy is on disk."));
                self.drop_view();
                return;
            }
        }
        self.drop_view();
        self.passphrase.clear();
        self.note(msg);
    }

    fn drop_view(&mut self) {
        self.docs.clear();
        self.pages.clear();
        self.page_images.clear();
        self.related.clear();
        self.due.clear();
        self.audit.clear();
        self.prescan = None;
        self.loaded = None;
        self.text.clear();
        self.agent_state = None;
    }

    fn refresh_spaces(&mut self) {
        let root = spaces_parent();
        let _ = std::fs::create_dir_all(&root);
        let mut found = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() && is_document_space(&path) {
                    let name = SpaceInfo::load(&path)
                        .map(|i| i.name)
                        .unwrap_or_else(|_| folder_name(&path));
                    found.push((name, path));
                }
            }
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        self.spaces = found;
        if self.picked >= self.spaces.len() {
            self.picked = 0;
        }
    }

    fn lock_screen(&mut self, ui: &mut egui::Ui, de: bool) {
        if self.spaces.is_empty() {
            self.refresh_spaces();
        }
        ui.heading(tr(de, "Dokumentenraum", "Document space"));
        ui.label(tr(
            de,
            "Der Raum ist gesperrt. Papier bleibt verschluesselt, bis Sie aufschliessen.",
            "The space is locked. Papers stay encrypted until you unlock.",
        ));
        if ui
            .button(tr(de, "Raeume neu lesen", "Refresh spaces"))
            .clicked()
        {
            self.refresh_spaces();
        }
        if self.spaces.is_empty() {
            ui.label(tr(
                de,
                "Noch kein Raum. Legen Sie einen an. Das Wiederherstellungsblatt wird einmal gezeigt.",
                "No space yet. Create one. The recovery sheet is shown once.",
            ));
            self.create_form(ui, de);
            return;
        }
        let labels: Vec<String> = self.spaces.iter().map(|(n, _)| n.clone()).collect();
        egui::ComboBox::from_label(tr(de, "Raum", "Space"))
            .selected_text(labels.get(self.picked).cloned().unwrap_or_default())
            .show_ui(ui, |ui| {
                for (i, label) in labels.iter().enumerate() {
                    ui.selectable_value(&mut self.picked, i, label);
                }
            });
        let picked_path = self.spaces.get(self.picked).map(|(_, path)| path.clone());
        if let Some(path) = picked_path {
            if let Ok(info) = SpaceInfo::load(&path) {
                if self.member.is_empty() {
                    if let Some(first) = info.members.first() {
                        self.member = first.id.clone();
                    }
                }
                let selected = info
                    .members
                    .iter()
                    .find(|m| m.id == self.member)
                    .map(|m| m.display_name.clone())
                    .unwrap_or_else(|| self.member.clone());
                egui::ComboBox::from_label(tr(de, "Mitglied", "Member"))
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for m in &info.members {
                            ui.selectable_value(&mut self.member, m.id.clone(), &m.display_name);
                        }
                    });
                if !info.recovery_confirmed {
                    ui.colored_label(
                        Color32::from_rgb(160, 40, 40),
                        tr(
                            de,
                            "Wiederherstellungsblatt noch nicht bestaetigt.",
                            "Recovery sheet not confirmed yet.",
                        ),
                    );
                }
            }
        }
        ui.add(
            egui::TextEdit::singleline(&mut self.passphrase)
                .password(true)
                .hint_text(tr(de, "Passphrase", "Passphrase")),
        );
        if ui.button(tr(de, "Aufschliessen", "Unlock")).clicked() {
            self.unlock();
        }
        ui.separator();
        ui.label(tr(de, "Neuen Raum anlegen", "Create a space"));
        self.create_form(ui, de);
    }

    fn create_form(&mut self, ui: &mut egui::Ui, de: bool) {
        if let Some(text) = self.recovery_text.clone() {
            ui.label(tr(
                de,
                "Drucken oder speichern Sie dieses Blatt, dann bestaetigen. Es wird nicht noch einmal gezeigt.",
                "Print or save this sheet, then confirm. It is not shown again.",
            ));
            let mut shown = text;
            ui.add(
                egui::TextEdit::multiline(&mut shown)
                    .desired_rows(4)
                    .interactive(false),
            );
            let path_edit = ui.add(
                egui::TextEdit::singleline(&mut self.recovery_path).hint_text(tr(
                    de,
                    "Pfad fuer die HTML-Datei",
                    "Path for the HTML file",
                )),
            );
            let _ = path_edit;
            if ui.button(tr(de, "Blatt speichern", "Save sheet")).clicked() {
                self.save_sheet();
            }
            if ui
                .button(tr(de, "Blatt ist verwahrt", "Sheet is stored"))
                .clicked()
            {
                self.confirm_sheet();
            }
            return;
        }
        ui.add(egui::TextEdit::singleline(&mut self.new_name).hint_text(tr(
            de,
            "Name des Raums",
            "Space name",
        )));
        ui.add(
            egui::TextEdit::singleline(&mut self.new_member).hint_text(tr(
                de,
                "Ihr Name",
                "Your name",
            )),
        );
        ui.add(
            egui::TextEdit::singleline(&mut self.passphrase)
                .password(true)
                .hint_text(tr(
                    de,
                    "Passphrase (mindestens 8)",
                    "Passphrase (at least 8)",
                )),
        );
        ui.add(
            egui::TextEdit::singleline(&mut self.passphrase_again)
                .password(true)
                .hint_text(tr(de, "Passphrase wiederholen", "Repeat passphrase")),
        );
        if ui.button(tr(de, "Raum anlegen", "Create space")).clicked() {
            self.create_space();
        }
    }

    fn create_space(&mut self) {
        if self.passphrase.chars().count() < 8 {
            self.note("Use at least 8 characters.");
            return;
        }
        if self.passphrase != self.passphrase_again {
            self.note("The passphrases differ.");
            self.passphrase.clear();
            self.passphrase_again.clear();
            return;
        }
        let parent = spaces_parent();
        let _ = std::fs::create_dir_all(&parent);
        let folder = parent.join(wikicraft_docs::layout::member_id(&self.new_name));
        let pass = SecretString::from(std::mem::take(&mut self.passphrase));
        self.passphrase_again.clear();
        match DocSpace::create(
            &folder,
            self.new_name.trim(),
            self.new_member.trim(),
            &pass,
            KdfCost::default(),
        ) {
            Ok((space, sheet)) => {
                self.recovery_text = Some(sheet.identity_text().to_string());
                self.recovery_html = sheet.to_html().ok();
                self.space = Some(space);
                self.member = wikicraft_docs::layout::member_id(&self.new_member);
                self.refresh_spaces();
                self.note("Space created. Store the recovery sheet, then confirm.");
            }
            Err(e) => self.note(format!("Could not create the space: {e}")),
        }
    }

    fn save_sheet(&mut self) {
        let Some(html) = &self.recovery_html else {
            self.note("No recovery sheet to save.");
            return;
        };
        let path = PathBuf::from(self.recovery_path.trim());
        if path.as_os_str().is_empty() {
            self.note("Choose a path outside the document space.");
            return;
        }
        if is_document_space(&path) {
            self.note("Refusing to write the recovery sheet inside a document space.");
            return;
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::write(&path, html) {
            Ok(()) => self.note(format!("Recovery sheet written to {}", path.display())),
            Err(e) => self.note(format!("Could not write the sheet: {e}")),
        }
    }

    fn confirm_sheet(&mut self) {
        let Some(space) = self.space.as_mut() else {
            return;
        };
        match space.confirm_recovery() {
            Ok(()) => {
                self.recovery_text = None;
                self.recovery_html = None;
                self.note("Recovery sheet confirmed. The space accepts documents.");
                self.reload_list();
            }
            Err(e) => self.note(format!("Could not confirm: {e}")),
        }
    }

    fn unlock(&mut self) {
        let Some((_, path)) = self.spaces.get(self.picked).cloned() else {
            self.note("No document space selected.");
            return;
        };
        let member = self.member.clone();
        let pass = SecretString::from(std::mem::take(&mut self.passphrase));
        match DocSpace::unlock(&path, &member, &pass) {
            Ok(space) => {
                self.space = Some(space);
                self.loaded = None;
                self.note("Unlocked.");
                if self.open_id.is_some() {
                    self.load_open();
                } else {
                    self.reload_list();
                }
            }
            Err(e) => self.note(format!("Unlock failed: {e}")),
        }
    }

    fn documents(&mut self, ui: &mut egui::Ui, de: bool) {
        if self.loaded != Some(Loaded::List) {
            self.reload_list();
        }
        ui.horizontal_wrapped(|ui| {
            ui.heading(tr(de, "Dokumente", "Documents"));
            if ui.button(tr(de, "Sperren", "Lock")).clicked() {
                self.lock_now("Document space locked.");
            }
            if ui.button(tr(de, "Aktualisieren", "Refresh")).clicked() {
                self.reload_list();
            }
        });
        self.agent_row(ui, de);
        let search = ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(tr(
            de,
            "Volltextsuche",
            "Full-text search",
        )));
        if search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.run_search();
        }
        ui.checkbox(&mut self.inbox_only, tr(de, "Nur Eingang", "Inbox only"));
        ui.horizontal_wrapped(|ui| {
            field(ui, &mut self.filter_type, "Type");
            field(ui, &mut self.filter_owner, "Owner");
            field(ui, &mut self.filter_issuer, "Issuer");
            field(ui, &mut self.filter_tag, "Tag");
            field(ui, &mut self.filter_year, "Year");
        });
        self.import_row(ui, de);
        self.scanner_row(ui, de);

        let visible: Vec<DocumentSummary> = self
            .docs
            .iter()
            .filter(|d| self.passes(d))
            .cloned()
            .collect();
        ui.horizontal(|ui| {
            ScrollArea::vertical()
                .id_salt("docs_list")
                .max_width(280.0)
                .show(ui, |ui| {
                    ui.set_min_width(260.0);
                    for doc in &visible {
                        let mark = if doc.inbox { "Inbox" } else { "Filed" };
                        let label = format!("{mark}  {}", doc.title);
                        let selected = self.open_id.as_deref() == Some(doc.id.as_str());
                        if ui.selectable_label(selected, label).clicked() {
                            self.open_id = Some(doc.id.clone());
                            self.load_open();
                        }
                    }
                    if visible.is_empty() {
                        ui.label(tr(de, "Keine Dokumente.", "No documents."));
                    }
                });
            ui.separator();
            self.viewer(ui, de);
        });
    }

    fn passes(&self, d: &DocumentSummary) -> bool {
        if self.inbox_only && !d.inbox {
            return false;
        }
        if !contains_fold(&self.filter_type, d.doc_type.as_deref().unwrap_or("")) {
            return false;
        }
        if !contains_fold(&self.filter_owner, d.owner.as_deref().unwrap_or("")) {
            return false;
        }
        if !contains_fold(&self.filter_issuer, d.issuer.as_deref().unwrap_or("")) {
            return false;
        }
        if !self.filter_tag.trim().is_empty()
            && !d.tags.iter().any(|t| contains_fold(&self.filter_tag, t))
        {
            return false;
        }
        if !self.filter_year.trim().is_empty() {
            let year = self.filter_year.trim();
            let on_paper = d.doc_date.as_deref().unwrap_or("").starts_with(year);
            let filed = d.added_at.starts_with(year);
            if !on_paper && !filed {
                return false;
            }
        }
        if let Some(ids) = &self.search_ids {
            if !ids.iter().any(|id| id == &d.id) {
                return false;
            }
        }
        true
    }

    /// Agent access (D5): the level agents may see and "Remember on this PC".
    fn agent_row(&mut self, ui: &mut egui::Ui, de: bool) {
        use wikicraft_docs::AgentLevel;
        let Some(space) = self.space.as_mut() else {
            return;
        };
        if self.agent_state.is_none() {
            let level = space.agent_level().unwrap_or(AgentLevel::Off);
            let remembered = DocSpace::has_remembered_key(space.root(), space.member());
            self.agent_state = Some((level, remembered));
        }
        let Some((level, remembered)) = self.agent_state else {
            return;
        };
        let mut msg: Option<String> = None;
        egui::CollapsingHeader::new(tr(de, "KI-Agenten (MCP)", "Agent access (MCP)"))
            .id_salt("docs-agent-access")
            .show(ui, |ui| {
                ui.label(tr(
                    de,
                    "Was Agenten sehen dürfen. Agenten lesen nur; jeder Zugriff steht im Protokoll.",
                    "What agents may see. Agents only read; every access is in the audit log.",
                ));
                ui.horizontal_wrapped(|ui| {
                    for (l, g, e) in [
                        (AgentLevel::Off, "Aus", "Off"),
                        (AgentLevel::Dates, "Termine", "Dates"),
                        (AgentLevel::Metadata, "Metadaten", "Metadata"),
                        (AgentLevel::Content, "Inhalt (Text)", "Content (text)"),
                    ] {
                        if ui.radio(level == l, tr(de, g, e)).clicked() && level != l {
                            match space.set_agent_level(l) {
                                Ok(()) => {
                                    self.agent_state = Some((l, remembered));
                                    msg = Some(format!("Agents may see: {}.", l.as_str()));
                                }
                                Err(err) => msg = Some(format!("Could not set the level: {err}")),
                            }
                        }
                    }
                });
                let mut on = remembered;
                if ui
                    .checkbox(
                        &mut on,
                        tr(de, "Schlüssel auf diesem PC merken", "Remember on this PC"),
                    )
                    .on_hover_text(tr(
                        de,
                        "Damit kann der MCP-Server den Bereich ohne Passphrase öffnen. Jede Person mit Zugang zu diesem Windows-Konto kann das dann auch.",
                        "Lets the MCP server open the space without the passphrase. Anyone with access to this Windows account can then do the same.",
                    ))
                    .changed()
                {
                    let r = if on { space.remember_key() } else { space.forget_key() };
                    match r {
                        Ok(()) => {
                            self.agent_state = Some((self.agent_state.map_or(level, |s| s.0), on));
                            msg = Some(if on {
                                "Key remembered on this PC.".to_string()
                            } else {
                                "Remembered key removed.".to_string()
                            });
                        }
                        Err(err) => msg = Some(format!("Credential store: {err}")),
                    }
                }
                if level != AgentLevel::Off && !remembered {
                    ui.label(tr(
                        de,
                        "Agenten können den Bereich erst öffnen, wenn der Schlüssel gemerkt ist.",
                        "Agents can only open the space once its key is remembered.",
                    ));
                }
            });
        if let Some(m) = msg {
            self.note(m);
        }
    }

    fn import_row(&mut self, ui: &mut egui::Ui, de: bool) {
        ui.horizontal(|ui| {
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.import_path).hint_text(tr(
                    de,
                    "Datei importieren (Quelle bleibt liegen)",
                    "Import a file (the source stays)",
                )),
            );
            if self.focus_import {
                edit.request_focus();
                self.focus_import = false;
            }
            if ui.button(tr(de, "Importieren", "Import")).clicked() {
                self.import_file();
            }
        });
    }

    fn import_file(&mut self) {
        let path = PathBuf::from(self.import_path.trim());
        let Some(space) = self.space.as_mut() else {
            self.note("Unlock a document space first.");
            return;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "document".to_string());
        match space.import_file(&path, &NewDocument::titled(&name)) {
            Ok(out) => {
                let id = out.id.clone();
                if out.duplicate_of.is_some() {
                    self.note("That file is already in the space.");
                } else {
                    self.note(format!("Imported {name} into the Inbox."));
                }
                self.open_id = Some(id);
                self.reload_list();
                self.load_open();
            }
            Err(e) => self.note(format!("Import failed: {e}")),
        }
    }

    fn scanner_row(&mut self, ui: &mut egui::Ui, de: bool) {
        egui::CollapsingHeader::new(tr(de, "Scanner", "Scanner")).show(ui, |ui| {
            if ui
                .button(tr(de, "Scanner suchen", "Look for scanners"))
                .clicked()
            {
                match scanner::list() {
                    Ok(list) => {
                        self.scanners = list.into_iter().map(|s| (s.id, s.name)).collect();
                        self.note(format!("{} scanner(s).", self.scanners.len()));
                    }
                    Err(e) => self.note(format!("Scanners: {e}")),
                }
            }
            if !self.scanners.is_empty() {
                let labels = self.scanners.clone();
                let shown = labels
                    .get(self.scanner_ix)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_default();
                egui::ComboBox::from_label(tr(de, "Geraet", "Device"))
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for (i, (_, name)) in labels.iter().enumerate() {
                            ui.selectable_value(&mut self.scanner_ix, i, name);
                        }
                    });
            }
            let preset_label = AREA_PRESETS
                .get(self.area_preset)
                .map(|(l, _)| *l)
                .unwrap_or("A4");
            egui::ComboBox::from_label(tr(de, "Bereich", "Area"))
                .selected_text(preset_label)
                .show_ui(ui, |ui| {
                    for (i, (label, _)) in AREA_PRESETS.iter().enumerate() {
                        ui.selectable_value(&mut self.area_preset, i, *label);
                    }
                });
            ui.horizontal(|ui| {
                if ui
                    .button(tr(de, "Vorschau 75 dpi", "Prescan 75 dpi"))
                    .clicked()
                {
                    let ctx = ui.ctx().clone();
                    self.do_prescan(&ctx);
                }
                if ui
                    .button(tr(de, "Scannen in den Eingang", "Scan into Inbox"))
                    .clicked()
                {
                    self.do_scan();
                }
            });
            if let Some(tex) = self.prescan.clone() {
                ui.label(tr(
                    de,
                    "Ziehen Sie ein Rechteck auf der Vorschau, oder nutzen Sie die Vorgabe.",
                    "Drag a rectangle on the prescan, or use the preset.",
                ));
                let full = tex.size_vec2();
                let scale = (420.0 / full.x).min(1.0);
                let shown = full * scale;
                let resp = ui.add(
                    egui::Image::new(&tex)
                        .fit_to_exact_size(shown)
                        .sense(Sense::click_and_drag()),
                );
                if resp.drag_started() {
                    self.drag_from = resp.interact_pointer_pos().map(|p| p.to_vec2());
                }
                if resp.dragged() {
                    if let (Some(from), Some(pos)) = (self.drag_from, resp.interact_pointer_pos()) {
                        self.drag_area =
                            area_from_drag(resp.rect, from, pos.to_vec2(), self.prescan_px);
                    }
                }
                if let Some(area) = self.drag_area {
                    ui.label(format!(
                        "Area {:.0},{:.0} {:.0} x {:.0} mm",
                        area.x, area.y, area.w, area.h
                    ));
                }
            }
        });
    }

    fn device_id(&self) -> Option<String> {
        self.scanners.get(self.scanner_ix).map(|(id, _)| id.clone())
    }

    fn do_prescan(&mut self, ctx: &egui::Context) {
        let Some(device) = self.device_id() else {
            self.note("Look for scanners first.");
            return;
        };
        match scanner::prescan(&device) {
            Ok(img) => {
                self.prescan_px = [img.width() as f32, img.height() as f32];
                self.drag_area = scanner::content_area(&img.to_luma8(), PRESCAN_DPI);
                let rgba = img.to_rgba8();
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                );
                self.prescan = Some(ctx.load_texture(
                    "wikicraft-prescan",
                    color,
                    egui::TextureOptions::LINEAR,
                ));
                self.note("Prescan ready. Drag a rectangle, or use the preset.");
            }
            Err(e) => self.note(format!("Prescan failed: {e}")),
        }
    }

    fn do_scan(&mut self) {
        let Some(device) = self.device_id() else {
            self.note("Look for scanners first.");
            return;
        };
        let area = self.drag_area.or_else(|| {
            AREA_PRESETS
                .get(self.area_preset)
                .and_then(|(_, key)| AreaMm::parse(key))
        });
        let mut req = ScanRequest::new(&device);
        req.dpi = 300;
        req.area = area;
        let result = match scanner::scan(&req) {
            Ok(r) => r,
            Err(e) => {
                self.note(format!("Scan failed: {e}"));
                return;
            }
        };
        if let Some(err) = &result.error {
            self.note(format!("Scanner stopped early: {err}"));
        }
        let (name, bytes) = match scanner::to_document(&result.pages, req.dpi, "scan") {
            Ok(v) => v,
            Err(e) => {
                self.note(format!("Could not build the scan: {e}"));
                return;
            }
        };
        let Some(space) = self.space.as_mut() else {
            return;
        };
        match space.import_bytes(&name, &bytes, &NewDocument::titled("Scan")) {
            Ok(out) => {
                self.open_id = Some(out.id);
                self.note("Scan is in the Inbox.");
                self.reload_list();
                self.load_open();
            }
            Err(e) => self.note(format!("Could not file the scan: {e}")),
        }
    }

    fn viewer(&mut self, ui: &mut egui::Ui, de: bool) {
        let Some(id) = self.open_id.clone() else {
            ui.label(tr(de, "Waehlen Sie ein Dokument.", "Select a document."));
            return;
        };
        self.attach_pages(ui.ctx());
        ScrollArea::vertical().id_salt("doc_viewer").show(ui, |ui| {
            ui.label(RichText::new(&self.title).strong());
            egui::Frame::NONE
                .fill(PAPER_FRAME)
                .inner_margin(8.0)
                .show(ui, |ui| {
                    if self.pages.is_empty() {
                        ui.label(tr(de, "Keine Seitenvorschau.", "No page preview."));
                    }
                    ui.horizontal(|ui| {
                        if ui.button("-").clicked() {
                            self.zoom = (self.zoom / 1.1).max(0.25);
                        }
                        if ui.button("+").clicked() {
                            self.zoom = (self.zoom * 1.1).min(4.0);
                        }
                        ui.label(format!("{:.0}%", self.zoom * 100.0));
                    });
                    let wheel = ui.input(|i| {
                        if i.modifiers.command {
                            i.smooth_scroll_delta.y
                        } else {
                            0.0
                        }
                    });
                    if wheel.abs() > 0.0 {
                        let factor = (wheel / 400.0).exp();
                        self.zoom = (self.zoom * factor).clamp(0.25, 4.0);
                    }
                    ui.horizontal(|ui| {
                        for (i, tex) in self.pages.iter().enumerate() {
                            let thumb = tex.size_vec2();
                            let s = 64.0 / thumb.y.max(1.0);
                            if ui
                                .add(egui::Image::new(tex).fit_to_exact_size(thumb * s))
                                .on_hover_text(format!("Page {}", i + 1))
                                .clicked()
                            {
                                // The page itself is the thumbnail; the full page is below.
                            }
                        }
                    });
                    for tex in &self.pages {
                        let size = tex.size_vec2() * self.zoom * 0.5;
                        ui.add(egui::Image::new(tex).fit_to_exact_size(size));
                        ui.add_space(6.0);
                    }
                });
            ui.separator();
            ui.label(tr(
                de,
                "Text (Korrektur gewinnt)",
                "Text (a correction wins)",
            ));
            ui.label(format!("Source: {}", self.text_source));
            ui.add(
                egui::TextEdit::multiline(&mut self.text)
                    .desired_rows(8)
                    .desired_width(f32::INFINITY),
            );
            if ui
                .button(tr(de, "Korrektur speichern", "Save correction"))
                .clicked()
            {
                self.save_text(&id);
            }
            if ui.button(tr(de, "Text lesen", "Read text")).clicked() {
                self.read_text(&id);
            }
            ui.separator();
            ui.label(tr(de, "Beschreibung", "Details"));
            field(ui, &mut self.title, "Title");
            type_box(ui, &self.type_names, &mut self.doc_type);
            field(ui, &mut self.owner, "Owner");
            field(ui, &mut self.issuer, "Issuer");
            field(ui, &mut self.tags, "Tags");
            field(ui, &mut self.notes, "Notes");
            if ui
                .button(tr(de, "Beschreibung speichern", "Save details"))
                .clicked()
            {
                self.save_meta(&id);
            }
            if ui
                .button(tr(de, "Vorschlag uebernehmen", "Apply suggestion"))
                .clicked()
            {
                self.apply_suggest(&id);
            }
            if ui.button(tr(de, "Ablegen", "File (leave Inbox)")).clicked() {
                self.file_doc(&id);
            }
            ui.separator();
            ui.label(tr(de, "Daten (JJJJ-MM-TT)", "Dates (YYYY-MM-DD)"));
            field(ui, &mut self.doc_date, "Document date");
            field(ui, &mut self.valid_from, "Valid from");
            field(ui, &mut self.expires_on, "Expires");
            field(ui, &mut self.renew_on, "Renews");
            field(ui, &mut self.notice, "Notice (3m)");
            field(ui, &mut self.anchor, "Notice from (expires|renew)");
            field(ui, &mut self.retain_until, "Retain until");
            ui.checkbox(
                &mut self.retain_manual,
                tr(de, "Aufbewahrung selbst gesetzt", "Retention set by hand"),
            );
            if ui.button(tr(de, "Daten speichern", "Save dates")).clicked() {
                self.save_dates(&id);
            }
            ui.separator();
            ui.label(tr(de, "Verwandte Dokumente", "Related documents"));
            let related = self.related.clone();
            for rel in related {
                if ui.button(format!("{} ({})", rel.title, rel.id)).clicked() {
                    self.open_id = Some(rel.id);
                    self.load_open();
                }
            }
            ui.horizontal(|ui| {
                field(ui, &mut self.link_id, "Link id");
                if ui.button(tr(de, "Verknuepfen", "Link")).clicked() {
                    self.add_link(&id);
                }
            });
        });
    }

    fn due_board(&mut self, ui: &mut egui::Ui, de: bool) {
        if self.loaded != Some(Loaded::Due) {
            self.reload_due();
        }
        ui.heading(tr(de, "Faellig", "Due"));
        ui.label(tr(
            de,
            "Abgelaufen, die naechsten 90 Tage, und Aufbewahrung zu Ende. Nichts wird geloescht.",
            "Overdue, the next 90 days, and retention ended. Nothing is deleted.",
        ));
        if ui.button(tr(de, "Aktualisieren", "Refresh")).clicked() {
            self.reload_due();
        }
        let rows = self.due.clone();
        for item in rows {
            let when = if item.days_left < 0 {
                format!("{} days ago", -item.days_left)
            } else {
                format!("in {} days", item.days_left)
            };
            let line = format!(
                "{}  {}  {}  {}",
                dates::iso(item.date),
                item.kind.label(),
                item.title,
                when
            );
            if ui.button(line).clicked() {
                self.open_id = Some(item.doc_id);
                self.want_documents = true;
                self.load_open();
            }
        }
        if self.due.is_empty() {
            ui.label(tr(de, "Nichts faellig.", "Nothing due."));
        }
    }

    fn audit_log(&mut self, ui: &mut egui::Ui, de: bool) {
        if self.loaded != Some(Loaded::Audit) {
            self.reload_audit();
        }
        ui.heading(tr(de, "Protokoll", "Audit log"));
        if ui.button(tr(de, "Aktualisieren", "Refresh")).clicked() {
            self.reload_audit();
        }
        ScrollArea::vertical().id_salt("docs_audit").show(ui, |ui| {
            for line in &self.audit {
                ui.label(line);
            }
        });
    }

    fn reload_list(&mut self) {
        let Some(space) = self.space.as_mut() else {
            return;
        };
        match space.list() {
            Ok(docs) => self.docs = docs,
            Err(e) => self.note(format!("List failed: {e}")),
        }
        self.loaded = Some(Loaded::List);
    }

    fn reload_due(&mut self) {
        let Some(space) = self.space.as_mut() else {
            return;
        };
        match space.due(dates::today(), 90) {
            Ok(items) => self.due = items,
            Err(e) => self.note(format!("Due list failed: {e}")),
        }
        self.loaded = Some(Loaded::Due);
    }

    fn reload_audit(&mut self) {
        let Some(space) = self.space.as_mut() else {
            return;
        };
        match space.audit_log() {
            Ok(rows) => {
                self.audit = rows
                    .into_iter()
                    .map(|e| {
                        format!(
                            "{}  {}  {}  {}",
                            e.at,
                            e.actor,
                            e.action,
                            e.doc_id.unwrap_or_default()
                        )
                    })
                    .collect();
            }
            Err(e) => self.note(format!("Audit log failed: {e}")),
        }
        self.loaded = Some(Loaded::Audit);
    }

    fn run_search(&mut self) {
        let q = self.search.trim().to_string();
        if q.is_empty() {
            self.search_ids = None;
            return;
        }
        let Some(space) = self.space.as_mut() else {
            return;
        };
        match space.search(&q) {
            Ok(ids) => {
                self.note(format!("{} match(es).", ids.len()));
                self.search_ids = Some(ids);
            }
            Err(e) => self.note(format!("Search failed: {e}")),
        }
    }

    fn load_open(&mut self) {
        let Some(id) = self.open_id.clone() else {
            return;
        };
        let Some(space) = self.space.as_mut() else {
            return;
        };
        let summary = space
            .list()
            .ok()
            .and_then(|rows| rows.into_iter().find(|d| d.id == id));
        let (text, source) = space.text(&id).unwrap_or_default();
        let dates = space.dates(&id).unwrap_or_default();
        let related = space.related(&id).unwrap_or_default();
        let bytes = space.original(&id).ok();
        let mime = space.mime_of(&id).unwrap_or_default();
        if let Some(doc) = summary {
            self.title = doc.title;
            self.doc_type = doc.doc_type.unwrap_or_default();
            self.owner = doc.owner.unwrap_or_default();
            self.issuer = doc.issuer.unwrap_or_default();
            self.tags = doc.tags.join(", ");
        }
        self.text = text;
        self.text_source = source.unwrap_or_else(|| "none".to_string());
        self.doc_date = dates.doc_date.map(dates::iso).unwrap_or_default();
        self.valid_from = dates.valid_from.map(dates::iso).unwrap_or_default();
        self.expires_on = dates.expires_on.map(dates::iso).unwrap_or_default();
        self.renew_on = dates.renew_on.map(dates::iso).unwrap_or_default();
        self.notice = dates.notice.map(|n| n.to_string()).unwrap_or_default();
        self.anchor = dates
            .notice_anchor
            .map(|a| a.as_str().to_string())
            .unwrap_or_default();
        self.retain_until = dates.retain_until.map(dates::iso).unwrap_or_default();
        self.retain_manual = dates.retain_manual;
        self.related = related;
        self.notes = space.notes_of(&id).unwrap_or_default();
        self.pages.clear();
        self.page_images.clear();
        if let Some(bytes) = bytes {
            self.pages_from(&mime, &bytes);
        }
    }

    fn pages_from(&mut self, mime: &str, bytes: &[u8]) {
        if mime == "application/pdf" {
            let Ok(pages) = wikicraft_docs::text::render_pdf_pages(bytes) else {
                return;
            };
            for page in pages {
                self.page_images.push(egui::ColorImage::from_gray(
                    [page.width() as usize, page.height() as usize],
                    page.as_raw(),
                ));
            }
            return;
        }
        if mime.starts_with("image/") {
            let Ok(img) = image::load_from_memory(bytes) else {
                return;
            };
            let rgba = img.to_rgba8();
            self.page_images
                .push(egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                ));
        }
    }

    fn attach_pages(&mut self, ctx: &egui::Context) {
        if !self.pages.is_empty() || self.page_images.is_empty() {
            return;
        }
        self.pages = self
            .page_images
            .iter()
            .enumerate()
            .map(|(i, img)| {
                ctx.load_texture(
                    format!("wikicraft-doc-page-{i}"),
                    img.clone(),
                    egui::TextureOptions::LINEAR,
                )
            })
            .collect();
    }
}

fn tr<'a>(de: bool, g: &'a str, e: &'a str) -> &'a str {
    if de {
        g
    } else {
        e
    }
}

fn field(ui: &mut egui::Ui, text: &mut String, hint: &str) {
    ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(220.0),
    );
}

fn type_box(ui: &mut egui::Ui, names: &[String], current: &mut String) {
    egui::ComboBox::from_label("Type")
        .selected_text(current.clone())
        .show_ui(ui, |ui| {
            ui.selectable_value(current, String::new(), "(none)");
            for name in names {
                ui.selectable_value(current, name.clone(), name);
            }
        });
}

fn contains_fold(filter: &str, value: &str) -> bool {
    let f = filter.trim();
    f.is_empty() || value.to_lowercase().contains(&f.to_lowercase())
}

fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn spaces_parent() -> PathBuf {
    if let Some(p) = std::env::var_os("WIKICRAFT_DOCSPACE") {
        let p = PathBuf::from(p);
        if is_document_space(&p) {
            return p.parent().map(Path::to_path_buf).unwrap_or(p);
        }
        return p;
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("wikicraft")
        .join("docspaces")
}

fn area_from_drag(rect: egui::Rect, from: Vec2, to: Vec2, px: [f32; 2]) -> Option<AreaMm> {
    if rect.width() < 1.0 || rect.height() < 1.0 || px[0] < 1.0 || px[1] < 1.0 {
        return None;
    }
    let a = (from - rect.min.to_vec2()) / Vec2::new(rect.width(), rect.height());
    let b = (to - rect.min.to_vec2()) / Vec2::new(rect.width(), rect.height());
    let x0 = a.x.min(b.x).clamp(0.0, 1.0) * px[0];
    let y0 = a.y.min(b.y).clamp(0.0, 1.0) * px[1];
    let x1 = a.x.max(b.x).clamp(0.0, 1.0) * px[0];
    let y1 = a.y.max(b.y).clamp(0.0, 1.0) * px[1];
    let mm = 25.4 / PRESCAN_DPI as f32;
    let w = (x1 - x0) * mm;
    let h = (y1 - y0) * mm;
    if w < 5.0 || h < 5.0 {
        return None;
    }
    Some(AreaMm {
        x: x0 * mm,
        y: y0 * mm,
        w,
        h,
    })
}

/// The id inside `[[doc:<id>]]`, after wiki-link parsing has split off a label.
pub fn doc_link_id(target: &str) -> Option<&str> {
    let id = target.strip_prefix("doc:")?.trim();
    if id.is_empty() {
        None
    } else {
        Some(id)
    }
}

impl DocsUi {
    fn save_text(&mut self, id: &str) {
        let Some(space) = self.space.as_mut() else {
            return;
        };
        let text = self.text.clone();
        match space.set_text_manual(id, &text) {
            Ok(()) => {
                self.text_source = "manual".to_string();
                self.note("Correction saved.");
            }
            Err(e) => self.note(format!("Could not save the text: {e}")),
        }
    }

    fn read_text(&mut self, id: &str) {
        let Some(space) = self.space.as_mut() else {
            return;
        };
        match space.extract_text_now(id) {
            Ok(ex) => {
                self.text = ex.text;
                self.text_source = ex.source.as_str().to_string();
                self.note(format!("Text read ({})", ex.source.as_str()));
            }
            Err(e) => self.note(format!("Could not read text: {e}")),
        }
    }

    fn save_meta(&mut self, id: &str) {
        let Some(space) = self.space.as_mut() else {
            return;
        };
        let tags: Vec<String> = self
            .tags
            .split(',')
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let update = MetaUpdate {
            title: Some(self.title.clone()),
            doc_type: Some((!self.doc_type.is_empty()).then(|| self.doc_type.clone())),
            issuer: Some((!self.issuer.is_empty()).then(|| self.issuer.clone())),
            owner: Some((!self.owner.is_empty()).then(|| self.owner.clone())),
            notes: Some(self.notes.clone()),
            tags: Some(tags),
        };
        match space.update_meta(id, &update) {
            Ok(()) => {
                self.note("Details saved.");
                self.loaded = None;
            }
            Err(e) => self.note(format!("Could not save details: {e}")),
        }
    }

    fn save_dates(&mut self, id: &str) {
        let Some(space) = self.space.as_mut() else {
            return;
        };
        let dates = DocDates {
            doc_date: dates::parse_date(&self.doc_date),
            valid_from: dates::parse_date(&self.valid_from),
            expires_on: dates::parse_date(&self.expires_on),
            renew_on: dates::parse_date(&self.renew_on),
            renew_every_months: None,
            notice: Notice::parse(&self.notice),
            notice_anchor: Anchor::parse(&self.anchor),
            retain_until: dates::parse_date(&self.retain_until),
            retain_manual: self.retain_manual,
        };
        match space.set_dates(id, &dates) {
            Ok(()) => self.note("Dates saved."),
            Err(e) => self.note(format!("Could not save dates: {e}")),
        }
    }

    fn apply_suggest(&mut self, id: &str) {
        let Some(space) = self.space.as_mut() else {
            return;
        };
        let today = dates::today();
        let suggestion = match space.suggest(id, today) {
            Ok(s) => s,
            Err(e) => {
                self.note(format!("No suggestion: {e}"));
                return;
            }
        };
        match space.apply_suggestion(id, &suggestion) {
            Ok(filled) => {
                self.note(if filled.is_empty() {
                    "Nothing empty to fill.".to_string()
                } else {
                    format!("Filled: {}", filled.join(", "))
                });
                self.load_open();
            }
            Err(e) => self.note(format!("Could not apply: {e}")),
        }
    }

    fn file_doc(&mut self, id: &str) {
        let Some(space) = self.space.as_mut() else {
            return;
        };
        match space.file(id) {
            Ok(()) => {
                self.note("Filed. It has left the Inbox.");
                self.reload_list();
            }
            Err(e) => self.note(format!("Could not file: {e}")),
        }
    }

    fn add_link(&mut self, id: &str) {
        let other = self.link_id.trim().to_string();
        let linked = {
            let Some(space) = self.space.as_mut() else {
                return;
            };
            space.link_related(id, &other)
        };
        match linked {
            Ok(()) => {
                self.note("Linked.");
                self.link_id.clear();
                self.related = self
                    .space
                    .as_mut()
                    .and_then(|space| space.related(id).ok())
                    .unwrap_or_default();
            }
            Err(e) => self.note(format!("Could not link: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::doc_link_id;

    #[test]
    fn doc_links_keep_the_id_and_ignore_page_links() {
        assert_eq!(doc_link_id("doc:abc"), Some("abc"));
        assert_eq!(doc_link_id("doc:"), None);
        assert_eq!(doc_link_id("guides/start"), None);
    }
}
