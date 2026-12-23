//! Tier 4: the WikiCraft part of the Craft Menu Bar Standard.
//!
//! `craft_biz_ui::bookend` draws `File Edit View [app menus] Window Help` and
//! the five Help dialogs. This module supplies the WikiCraft items (File and
//! View additions plus the Insert, Modify and Commands menus), the helpers the
//! menu actions use, and the `--smoke` / test check (menu standard, no shared
//! shortcuts, no tofu in either language).

use craft_biz_ui::bookend::{self, Spec};
use craft_biz_ui::menu::{self, Item, Menu};
use craft_biz_ui::skins::SkinId;
use craft_biz_ui::theme;
use egui::{Key, Modifiers};
use serde_json::{json, Value};

/// MCD sections the Ingest drawer and Commands menu offer.
pub const MCD_SECTIONS: [(&str, &str, &str); 5] = [
    ("standards", "Standards", "Standards"),
    ("patterns", "Patterns", "Muster"),
    ("operations", "Operations", "Betrieb"),
    ("troubleshooting", "Troubleshooting", "Fehlersuche"),
    ("architecture", "Architecture", "Architektur"),
];

/// The app state the menus depend on (enabled and checked flags).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MenuState {
    /// 0 Pages, 1 ADRs, 2 Search, 3 Graph, 4 Documents, 5 Due, 6 Audit, 7 Vault.
    pub view: usize,
    pub has_page: bool,
    pub editing: bool,
    pub import_drawer: bool,
    pub gh_drawer: bool,
    pub export_drawer: bool,
    pub mcd_found: bool,
    /// Craft skins on (otherwise the suite theme).
    pub skin_on: bool,
    /// Index of the current skin in `SkinId::ALL`.
    pub skin: usize,
    /// Animated backdrop allowed (off = still frame, reduced motion).
    pub animate: bool,
    pub skin_drawer: bool,
}

/// What WikiCraft adds to the bookend: (File items, View items, middle menus).
pub fn app_menus(s: &MenuState, de: bool) -> (Vec<Item>, Vec<Item>, Vec<Menu>) {
    let t = |g: &str, e: &str| bookend::t(de, g, e).to_string();
    let cmd = Modifiers::COMMAND;
    let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
    let none = Modifiers::NONE;
    let need_edit = t(
        "Zuerst eine Seite bearbeiten (F2).",
        "Edit a page first (F2).",
    );
    let need_page = t("Zuerst eine Seite auswählen.", "Select a page first.");

    let file = vec![
        Item::action(t("Neue Seite...", "New Page..."), "file.new_page")
            .key(cmd, Key::N)
            .key_text("Ctrl+N"),
        Item::action(t("Seite speichern", "Save Page"), "file.save_page")
            .key(cmd, Key::S)
            .key_text("Ctrl+S")
            .enabled(s.editing)
            .hint(need_edit.clone()),
        Item::sep(),
        Item::action(
            t("Ordner importieren...", "Import Folder..."),
            "file.import",
        ),
        Item::action(
            t("Dokumente importieren...", "Import Documents..."),
            "file.import_docs",
        )
        .key(cmd, Key::O)
        .key_text("Ctrl+O"),
        Item::action(
            t("Statische Website exportieren...", "Export Static Site..."),
            "file.export",
        )
        .key(cmd, Key::E)
        .key_text("Ctrl+E"),
        Item::action(
            t("Website-Ordner öffnen", "Open Site Folder"),
            "file.open_site",
        ),
        Item::sep(),
        Item::action(t("Neu laden", "Refresh"), "app.refresh")
            .key(none, Key::F5)
            .key_text("F5"),
    ];

    let view = vec![
        Item::action(t("Seiten", "Pages"), "view.pages").checked(s.view == 0),
        Item::action(t("ADR-Matrix", "ADR Matrix"), "view.adrs").checked(s.view == 1),
        Item::action(t("Suche", "Search"), "view.search").checked(s.view == 2),
        Item::action(t("Wiki-Graph", "Wiki Graph"), "view.graph").checked(s.view == 3),
        Item::sep(),
        Item::action(t("Dokumente", "Documents"), "view.documents").checked(s.view == 4),
        Item::action(t("Fällig", "Due Board"), "view.due").checked(s.view == 5),
        Item::action(t("Protokoll", "Audit Log"), "view.audit").checked(s.view == 6),
        Item::sep(),
        Item::action(t("Notizen", "Vault"), "view.vault").checked(s.view == 7),
        Item::sep(),
        Item::action(t("Import-Leiste", "Ingest Drawer"), "view.import_drawer")
            .checked(s.import_drawer),
        Item::action(
            t("GitHub-Wiki-Leiste", "GitHub Wiki Drawer"),
            "view.gh_drawer",
        )
        .checked(s.gh_drawer),
        Item::action(t("Export-Leiste", "Export Drawer"), "view.export_drawer")
            .checked(s.export_drawer),
        Item::sep(),
        Item::sub(t("Skin", "Skin"), skin_items(s, de)),
    ];

    let edit_only = |it: Item| it.enabled(s.editing).hint(need_edit.clone());
    let insert = Menu::new(
        t("Einfügen", "Insert"),
        vec![
            edit_only(
                Item::action(t("Wiki-Link [[...]]", "Wiki-Link [[...]]"), "insert.link")
                    .key(cmd, Key::K)
                    .key_text("Ctrl+K"),
            ),
            edit_only(Item::action(t("Codeblock", "Code Block"), "insert.code")),
            edit_only(Item::action(t("Tabelle", "Table"), "insert.table")),
            edit_only(Item::action(t("Überschrift", "Heading"), "insert.heading")),
            Item::sep(),
            Item::action(t("Neue ADR anlegen", "Create ADR Record"), "insert.adr"),
        ],
    );

    let modify = Menu::new(
        t("Ändern", "Modify"),
        vec![
            Item::action(t("Seite bearbeiten", "Edit Page"), "modify.edit")
                .key(none, Key::F2)
                .key_text("F2")
                .enabled(s.has_page && !s.editing)
                .hint(need_page),
            edit_only(Item::action(
                t("Änderungen verwerfen", "Discard Changes"),
                "modify.discard",
            )),
            Item::sep(),
            edit_only(Item::action(
                t("Markdown aufräumen", "Tidy Markdown"),
                "modify.tidy",
            )),
        ],
    );

    let mcd_hint = t(
        "mcp-central-docs wurde nicht gefunden.",
        "mcp-central-docs was not found.",
    );
    let mcd_items: Vec<Item> = MCD_SECTIONS
        .iter()
        .map(|(dir, en, de_label)| {
            Item::action(if de { *de_label } else { *en }, &format!("cmd.mcd.{dir}"))
                .enabled(s.mcd_found)
                .hint(mcd_hint.clone())
        })
        .collect();

    let commands = Menu::new(
        t("Befehle", "Commands"),
        vec![
            Item::action(t("Volltextsuche", "Run FTS Search"), "cmd.search")
                .key(cmd_shift, Key::F)
                .key_text("Ctrl+Shift+F"),
            Item::action(t("Demo-Inhalte laden", "Seed Demo"), "cmd.seed"),
            Item::sub(
                t("MCD-Abschnitt importieren", "Ingest MCD Section"),
                mcd_items,
            ),
            Item::sep(),
            Item::action(t("GitHub-Wiki holen", "Pull GitHub Wiki"), "cmd.gh_pull"),
            Item::action(t("GitHub-Wiki senden", "Push GitHub Wiki"), "cmd.gh_push"),
            Item::action(
                t("GitHub-Wiki-Status", "GitHub Wiki Status"),
                "cmd.gh_status",
            ),
            Item::sep(),
            Item::action(
                t("Website jetzt exportieren", "Export Site Now"),
                "cmd.export",
            ),
            Item::sep(),
            Item::action(
                t("Alle Dokumentenräume sperren", "Lock All Document Spaces"),
                "cmd.docs_lock",
            ),
        ],
    );

    (file, view, vec![insert, modify, commands])
}

/// View > Skin: suite theme or one of the shared craft skins, plus the
/// Daylight switch, still/animated backdrop and the settings drawer.
fn skin_items(s: &MenuState, de: bool) -> Vec<Item> {
    let t = |g: &str, e: &str| bookend::t(de, g, e).to_string();
    let need_skin = t("Zuerst einen Skin einschalten.", "Turn a skin on first.");
    let mut items = vec![
        Item::action(
            t("Suite-Design (Standard)", "Suite Theme (Default)"),
            "view.skin.off",
        )
        .checked(!s.skin_on),
        Item::sep(),
    ];
    for (i, skin) in SkinId::ALL.iter().enumerate() {
        items.push(
            Item::action(skin.label(), &format!("view.skin.id.{i}"))
                .checked(s.skin_on && s.skin == i),
        );
    }
    items.push(Item::sep());
    items.push(Item::action(
        t("Nächster Skin", "Next Skin"),
        "view.skin.next",
    ));
    items.push(
        Item::action(t("Tag / Nacht", "Day / Night"), "view.skin.daylight")
            .enabled(s.skin_on)
            .hint(need_skin.clone()),
    );
    items.push(
        Item::action(
            t("Hintergrund animieren", "Animate Backdrop"),
            "view.skin.animate",
        )
        .checked(s.animate)
        .enabled(s.skin_on)
        .hint(need_skin),
    );
    items.push(
        Item::action(
            t("Skin-Einstellungen", "Skin Settings Drawer"),
            "view.skin_drawer",
        )
        .checked(s.skin_drawer),
    );
    items
}

/// Full menu bar for `s` in one language, as the window draws it.
pub fn full_menus(s: &MenuState, de: bool) -> Vec<Menu> {
    let (file, view, middle) = app_menus(s, de);
    let spec = Spec {
        name: "WikiCraft",
        version: env!("CARGO_PKG_VERSION"),
        description: "",
        repository: "",
        docs: &[],
        dark: true,
        zoom: 1.0,
        lang_de: de,
        file,
        view,
        middle,
    };
    // Since craft-biz 0.3.8 the shared titles follow the catalog locale, which
    // `Bar::show` sets from the spec before it builds the menus. Do the same here.
    craft_biz_ui::catalog::set_german(de);
    bookend::menus(&spec)
}

/// Labels drawn outside the menus (top button row, drawers, headings) that
/// the tofu guard must also cover.
pub const BODY_LABELS: &[&str] = &[
    "WikiCraft Studio",
    "ADR Matrix",
    "Wiki Graph",
    "Quick FTS5 search...",
    "Ingest Docs [+]",
    "Ingest Docs [-]",
    "GH Wiki [+]",
    "GH Wiki [-]",
    "Export Site [+]",
    "Export Site [-]",
    "Seed Demo",
    "Documentation Tree",
    "Formal lifecycle records: proposed -> accepted/rejected -> superseded",
    "Full-Text Documentation Search (SQLite FTS5)",
    "Architecture Decision Records (ADRs)",
    "Skins",
    "Use Skins",
    "Back to Suite Theme",
    "Next skin (View > Skin)",
    "Documents",
    "Due",
    "Audit",
    "MCD repository not found automatically.",
];

/// `--smoke` / test check over every shared skin as WikiCraft paints it
/// (suite tokens taken from the skin): text >= 7:1 and weak and accent
/// text >= 4.5:1 on the card, the drawers and the canvas.
pub fn skin_check() -> Result<Value, String> {
    let mut errors = Vec::new();
    for skin in SkinId::ALL {
        let t = skin.palette(skin.recommended_decor()).tokens();
        for (bg_name, bg) in [
            ("card", t.surface),
            ("drawer", t.sunken),
            ("canvas", t.canvas),
        ] {
            for (what, fg, min) in [
                ("text", t.text, 7.0),
                ("weak text", t.text_weak, 4.5),
                ("accent text", t.accent, 4.5),
            ] {
                let c = theme::contrast(fg, bg);
                if c < min {
                    errors.push(format!("{}: {what} on {bg_name} is {c:.2}:1", skin.label()));
                }
            }
        }
    }
    if errors.is_empty() {
        Ok(json!({ "skins": SkinId::ALL.len() }))
    } else {
        Err(errors.join("\n"))
    }
}

/// `--smoke` / test check over both languages, with every item enabled and
/// disabled: the bookend layout and Help suite, no shortcut used twice, and
/// no label without glyphs in the bundled fonts.
pub fn menu_check() -> Result<Value, String> {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    let mut warm = ctx.run_ui(egui::RawInput::default(), |_| {});
    warm.textures_delta.clear();

    let states = [
        MenuState::default(),
        MenuState {
            view: 0,
            has_page: true,
            editing: true,
            import_drawer: true,
            gh_drawer: true,
            export_drawer: true,
            mcd_found: true,
            skin_on: true,
            skin: 3,
            animate: true,
            skin_drawer: true,
        },
    ];
    let mut errors = Vec::new();
    let mut out = serde_json::Map::new();
    let extra: Vec<String> = BODY_LABELS
        .iter()
        .chain(crate::vault_ui::LABELS)
        .map(|s| s.to_string())
        .collect();
    for de in [false, true] {
        let lang = if de { "de" } else { "en" };
        for s in &states {
            let menus = full_menus(s, de);
            if !de {
                if let Err(e) = bookend::check(&menus) {
                    errors.push(format!("[{lang}] {e}"));
                }
            }
            if let Err(e) = menu::parity(&menus, &[]) {
                errors.push(format!("[{lang}] {e}"));
            }
            for (label, chars) in menu::tofu_report(&ctx, &menus, &extra) {
                errors.push(format!("[{lang}] tofu in {label:?}: {chars:?}"));
            }
            out.insert(
                lang.into(),
                json!({
                    "menus": menus.iter().map(|m| m.title.clone()).collect::<Vec<_>>(),
                    "items": menu::leaves(&menus).len(),
                }),
            );
        }
    }
    let mut drain = ctx.run_ui(egui::RawInput::default(), |_| {});
    drain.textures_delta.clear();
    if errors.is_empty() {
        Ok(Value::Object(out))
    } else {
        errors.dedup();
        Err(errors.join("\n"))
    }
}

/// Insert `snippet` at char index `at` (clamped). Returns the new text and the
/// char index just after the snippet.
pub fn insert_at(text: &str, at: usize, snippet: &str) -> (String, usize) {
    let n = text.chars().count();
    let at = at.min(n);
    let byte = text
        .char_indices()
        .nth(at)
        .map(|(b, _)| b)
        .unwrap_or(text.len());
    let mut out = String::with_capacity(text.len() + snippet.len());
    out.push_str(&text[..byte]);
    out.push_str(snippet);
    out.push_str(&text[byte..]);
    (out, at + snippet.chars().count())
}

/// Tidy Markdown without changing what it renders: outside code fences,
/// whitespace-only lines become empty and runs of blank lines collapse to
/// one; trailing blank lines are dropped and the text ends with one newline.
/// Trailing spaces on text lines are kept (two spaces are a hard line break).
pub fn tidy_markdown(src: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut in_fence = false;
    let mut prev_blank = false;
    for line in src.lines() {
        let fence = line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~");
        if in_fence {
            out.push(line);
            if fence {
                in_fence = false;
            }
            prev_blank = false;
            continue;
        }
        if fence {
            in_fence = true;
            out.push(line);
            prev_blank = false;
            continue;
        }
        if line.trim().is_empty() {
            if !prev_blank && !out.is_empty() {
                out.push("");
            }
            prev_blank = true;
        } else {
            out.push(line);
            prev_blank = false;
        }
    }
    while out.last() == Some(&"") {
        out.pop();
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

/// Next free `ADR-NNN` id after the highest numbered one.
pub fn next_adr_id<'a>(ids: impl IntoIterator<Item = &'a str>) -> String {
    let max = ids
        .into_iter()
        .filter_map(|id| id.strip_prefix("ADR-"))
        .filter_map(|n| n.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("ADR-{:03}", max + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_bar_meets_the_standard_with_no_tofu_and_no_shared_shortcuts() {
        let r = menu_check();
        assert!(r.is_ok(), "{r:?}");
    }

    #[test]
    fn bar_has_all_eight_menus_in_order() {
        let titles: Vec<String> = full_menus(&MenuState::default(), false)
            .into_iter()
            .map(|m| m.title)
            .collect();
        assert_eq!(
            titles,
            ["File", "Edit", "View", "Insert", "Modify", "Commands", "Window", "Help"]
        );
        let de: Vec<String> = full_menus(&MenuState::default(), true)
            .into_iter()
            .map(|m| m.title)
            .collect();
        assert_eq!(
            de,
            [
                "Datei",
                "Bearbeiten",
                "Ansicht",
                "Einfügen",
                "Ändern",
                "Befehle",
                "Fenster",
                "Hilfe"
            ]
        );
    }

    #[test]
    fn editor_items_follow_the_edit_state() {
        let find = |menus: &[Menu], label: &str| {
            menu::leaves(menus)
                .into_iter()
                .find(|i| i.label == label)
                .map(|i| i.enabled)
        };
        let idle = full_menus(&MenuState::default(), false);
        assert_eq!(find(&idle, "Save Page"), Some(false));
        assert_eq!(find(&idle, "Code Block"), Some(false));
        assert_eq!(find(&idle, "Create ADR Record"), Some(true));
        let editing = full_menus(
            &MenuState {
                has_page: true,
                editing: true,
                ..MenuState::default()
            },
            false,
        );
        assert_eq!(find(&editing, "Save Page"), Some(true));
        assert_eq!(find(&editing, "Code Block"), Some(true));
        assert_eq!(find(&editing, "Edit Page"), Some(false));
    }

    #[test]
    fn every_skin_is_readable_in_wikicraft() {
        let r = skin_check();
        assert!(r.is_ok(), "{r:?}");
    }

    #[test]
    fn skin_menu_lists_suite_theme_and_every_skin() {
        let leaves = |s: &MenuState| {
            menu::leaves(&full_menus(s, false))
                .into_iter()
                .map(|i| (i.label.clone(), i.checked, i.enabled))
                .collect::<Vec<_>>()
        };
        let off = leaves(&MenuState::default());
        assert!(off
            .iter()
            .any(|(l, c, _)| l == "Suite Theme (Default)" && *c == Some(true)));
        for skin in SkinId::ALL {
            assert!(
                off.iter().any(|(l, _, _)| l == skin.label()),
                "{skin:?} missing"
            );
        }
        assert!(off.iter().any(|(l, _, e)| l == "Day / Night" && !*e));
        let on = leaves(&MenuState {
            skin_on: true,
            skin: 8,
            ..MenuState::default()
        });
        assert!(on
            .iter()
            .any(|(l, c, _)| l == SkinId::ALL[8].label() && *c == Some(true)));
        assert!(on
            .iter()
            .any(|(l, c, _)| l == "Suite Theme (Default)" && *c == Some(false)));
    }

    #[test]
    fn insert_at_counts_chars_not_bytes() {
        let (s, at) = insert_at("Grüße", 3, "[[x]]");
        assert_eq!(s, "Grü[[x]]ße");
        assert_eq!(at, 8);
        let (s, at) = insert_at("ab", 99, "!");
        assert_eq!((s.as_str(), at), ("ab!", 3));
    }

    #[test]
    fn tidy_collapses_blank_runs_but_keeps_fences_and_hard_breaks() {
        let src = "# T\n\n\n\nline with break  \nnext\n   \n```\n\n\n code\n```\n\n\n";
        assert_eq!(
            tidy_markdown(src),
            "# T\n\nline with break  \nnext\n\n```\n\n\n code\n```\n"
        );
        assert_eq!(tidy_markdown(""), "\n");
    }

    #[test]
    fn next_adr_id_skips_past_the_highest_number() {
        assert_eq!(next_adr_id(["ADR-001", "ADR-011", "ADR-010"]), "ADR-012");
        assert_eq!(next_adr_id(["other"]), "ADR-001");
    }
}
