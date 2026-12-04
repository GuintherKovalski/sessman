// A windowed app on Windows: no console window behind scope. Its commands (`scope list`, the
// status line) borrow the terminal's console or write to the pipe they are given.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod control;
mod diffview;
#[cfg(test)]
mod e2e;
mod dictation;
mod dragscroll;
mod find;
mod goal;
mod history;
mod images;
mod names;
mod newinfo;
mod notify;
mod orchestration;
mod overview;
mod platform;
mod processes;
mod queue;
mod refine;
mod runner;
mod search;
mod markdown;
mod models;
mod session;
mod settings;
mod shared;
mod state;
mod status;
mod style;
mod templates;
mod theme;
mod update;
mod verdict;
mod workspaces;

fn main() -> eframe::Result {
    if std::env::args().nth(1).as_deref() == Some("statusline") {
        platform::attach_console();
        status::run();
        return Ok(());
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| control::is_command(a)) {
        platform::attach_console();
        std::process::exit(control::cli(&args));
    }
    update::clean_up_old();
    settings::adopt_old_config();
    runner::fix_path();
    images::watch_paste();
    let options = eframe::NativeOptions {
        viewport: viewport(),
        // Window size and position, panel widths and scroll positions (egui's own memory).
        persistence_path: Some(settings::config_dir().join("window.ron")),
        ..Default::default()
    };
    eframe::run_native(
        "scope",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(&cc.egui_ctx)))),
    )
}

/// The window: content runs under a transparent title bar, so the app's own top bar holds the
/// macOS window buttons instead of them covering the panels. (Windows keeps its own title bar;
/// these options are macOS's.)
fn viewport() -> eframe::egui::ViewportBuilder {
    eframe::egui::ViewportBuilder::default()
        .with_inner_size([1400.0, 850.0])
        .with_title("scope")
        // The same image scripts/bundle.sh puts in scope.app, so running and quit look alike.
        .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("valid icon"))
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false)
}

#[cfg(test)]
mod tests {
    #[test]
    fn window_content_runs_under_the_title_bar() {
        let v = super::viewport();
        assert_eq!(v.fullsize_content_view, Some(true));
        assert_eq!(v.title_shown, Some(false));
        assert_eq!(v.titlebar_shown, Some(false));
        assert!(super::app::TITLE_BAR_HEIGHT >= 28.0, "room for the macOS window buttons");
    }
}
