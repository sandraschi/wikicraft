//! `wikicraft`: Standalone binary entrypoint for WikiCraft Studio.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use craft_biz_ui::shell;
use eframe::egui;
use wikicraft_app::WikiCraftApp;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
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
