//! `wikicraft`: the WikiCraft window on the craft-biz-ui suite shell.
//! `wikicraft --classic` opens the earlier bookend window (own skin drawer).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use craft_biz_ui::app::{self, Args, Shell};
use craft_biz_ui::shell;
use eframe::egui;
use wikicraft_app::suite::{settings_file, WikiSuite};
use wikicraft_app::WikiCraftApp;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if !args.iter().any(|a| a == "--classic") {
        suite_window(args);
        return Ok(());
    }
    classic_window(args)
}

/// The standard craft window. Exits the process with the right code.
fn suite_window(raw: Vec<String>) {
    // `--note <id>` was the old spelling of `--select <id>`.
    let raw = raw.into_iter().skip(1).map(|a| {
        if a == "--note" {
            "--select".to_string()
        } else {
            a
        }
    });
    let args = match Args::parse_from(raw) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(if e == app::HELP { 0 } else { 2 });
        }
    };
    if args.smoke {
        // The WikiCraft menu labels in both languages against the bundled
        // fonts, and every shared skin's contrast, as before the move.
        for (what, r) in [
            ("menu", wikicraft_app::menus::menu_check()),
            ("skins", wikicraft_app::menus::skin_check()),
        ] {
            if let Err(e) = r {
                eprintln!("smoke: {what}: {e}");
                std::process::exit(1);
            }
        }
    }
    let db = args.db.clone().unwrap_or_else(wikicraft_app::default_db);
    let suite = match WikiSuite::open(db) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let settings = settings_file();
    if let Some(parent) = settings.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut sh = Shell::new(suite, Some(settings)).with_args(&args);
    if args.smoke {
        match sh.smoke() {
            Ok(v) => {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("smoke: {e}");
                std::process::exit(1);
            }
        }
    }
    if let Err(e) = sh.run(args.size.or(Some((1280.0, 800.0)))) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn classic_window(args: Vec<String>) -> eframe::Result<()> {
    if args.iter().any(|a| a == "--smoke") {
        // Tier 4: the real WikiCraft menu bar in both languages, the Help
        // suite, no shared shortcuts, and no tofu in labels.
        // Tier 6: every shared skin keeps WikiCraft's text readable.
        let menus = wikicraft_app::menus::menu_check();
        let skins = wikicraft_app::menus::skin_check();
        match (menus, skins) {
            (Ok(v), Ok(s)) => {
                println!("smoke: ok (wikicraft) {v} skins {s}");
                return Ok(());
            }
            (Err(e), _) => {
                eprintln!("smoke: menu: {e}");
                std::process::exit(1);
            }
            (_, Err(e)) => {
                eprintln!("smoke: skins: {e}");
                std::process::exit(1);
            }
        }
    }

    let arg_after = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };

    let mut app = match WikiCraftApp::open_default() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };

    // Review snapshots: `--note <identifier>` opens a vault note in View > Vault,
    // `--screenshot <png>` saves the window after a few frames and closes it.
    if let Some(note) = arg_after("--note") {
        app.open_vault_note(&note);
    }
    if let Some(png) = arg_after("--screenshot") {
        app.snapshot_to(std::path::PathBuf::from(png));
    }

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1160.0, 740.0])
            .with_min_inner_size([800.0, 500.0])
            .with_title("WikiCraft Studio"),
        ..Default::default()
    };

    eframe::run_native(
        "WikiCraft",
        native_options,
        Box::new(move |cc| {
            shell::install(&cc.egui_ctx, app.settings());
            Ok(Box::new(app))
        }),
    )
}
