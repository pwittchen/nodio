//! nodio — the Tauri app (SPEC §11).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod chrome;
mod cli;
mod commands;
mod config;
mod control;
mod export;
mod fs_ops;
mod git;
mod git_files;
mod git_history;
mod git_sync;
mod mcp;
mod menu;
mod state;
mod themes;
mod transcribe;
mod update;
mod weather;
mod workspace;

use tauri::http::{Response, StatusCode};
use tauri::{Emitter, LogicalPosition, LogicalSize, Manager, WindowEvent};

use state::AppState;

fn main() {
    // `nodio <command>`: the command line (SPEC §4.7), `nodio mcp` included (§4.6).
    let args: Vec<String> = std::env::args().skip(1).collect();
    if cli::wanted(&args) {
        std::process::exit(cli::main(&args));
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::new())
        .manage(control::Pending::default())
        .menu(menu::build)
        .on_menu_event(|app, event| {
            // A command chosen while the window is hidden (closed) brings it back first.
            let hidden = app
                .get_webview_window("main")
                .is_some_and(|w| !w.is_visible().unwrap_or(true));
            if hidden {
                control::bring_to_front(app);
            }
            let _ = app.emit("menu", event.id().0.as_str());
        })
        .register_asynchronous_uri_scheme_protocol("nodio-img", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            std::thread::spawn(move || responder.respond(serve_image(&app, request.uri().path())));
        })
        .setup(|app| {
            let state = app.state::<AppState>();
            let cfg = state.config();
            if !cfg.workspace.path.is_empty() {
                let path = config::expand_tilde(&cfg.workspace.path);
                if path.is_dir() {
                    if let Err(e) = state.open_workspace(app.handle(), &path) {
                        commands::notice(app.handle(), e, "error", None);
                    }
                } else if let Ok(mut m) = state.missing_workspace.lock() {
                    *m = Some(path.display().to_string());
                }
            }
            state.mcp.start_if_enabled(app.handle());
            control::serve(app.handle());
            update::start_background_checks(app.handle());
            if let Some(window) = app.get_webview_window("main") {
                let g = &cfg.window;
                let _ = window.set_size(LogicalSize::new(g.width, g.height));
                match (g.x, g.y) {
                    (Some(x), Some(y)) => {
                        let _ = window.set_position(LogicalPosition::new(x, y));
                    }
                    _ => {
                        let _ = window.center();
                    }
                }
                window.show()?;
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            let app = window.app_handle();
            let state = app.state::<AppState>();
            match event {
                WindowEvent::Moved(_) | WindowEvent::Resized(_) if window.label() == "main" => {
                    remember_geometry(window, &state);
                }
                WindowEvent::Focused(focused) if window.label() == "main" => {
                    state.transcribe.main_focus_changed(app, *focused);
                    if !*focused {
                        return;
                    }
                    control::refresh(app);
                    if let Ok(ws) = state.ws() {
                        ws.refresh_git_later(app);
                    }
                }
                WindowEvent::Destroyed if window.label() == "main" => {
                    state.save_config();
                    if let Ok(ws) = state.ws() {
                        ws.save_index();
                        ws.save_state();
                    }
                    state.mcp.shutdown();
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::startup,
            commands::get_config,
            commands::set_config,
            commands::set_state,
            commands::open_workspace,
            commands::remove_workspace,
            commands::create_default_workspace,
            commands::list_tree,
            commands::list_notes,
            commands::list_folders,
            commands::read_note,
            commands::write_note,
            commands::create_note,
            commands::create_note_titled,
            commands::create_spreadsheet,
            commands::create_presentation,
            commands::daily_note,
            commands::create_from_template,
            commands::create_folder,
            commands::rename,
            commands::rename_from_title,
            commands::move_entry,
            commands::duplicate,
            commands::count_notes,
            commands::exclusive_images,
            commands::trash,
            commands::undo_trash,
            commands::import_image,
            commands::import_files,
            commands::unused_images,
            commands::trash_images,
            commands::download_remote_images,
            commands::render_note,
            commands::toggle_task,
            commands::toggle_task_on_disk,
            commands::table_action,
            commands::format_tables,
            commands::eval_formula,
            commands::functions,
            commands::table_csv,
            commands::table_markdown,
            commands::search,
            commands::home_data,
            commands::list_tasks,
            commands::git_status,
            commands::git_files,
            commands::note_history,
            commands::note_version,
            commands::git_sync_plan,
            commands::git_sync,
            commands::git_discard,
            commands::list_themes,
            commands::get_theme,
            commands::export_html,
            commands::export_html_string,
            commands::print_html,
            commands::export_csv,
            commands::set_traffic_lights,
            commands::reveal_in_finder,
            commands::open_with_default_app,
            commands::kayet_installed,
            commands::open_in_kayet,
            commands::open_url,
            commands::absolute_path,
            commands::read_config_text,
            commands::write_config_text,
            commands::transcription_status,
            commands::transcription_start,
            commands::transcription_stop,
            commands::transcription_model,
            commands::transcription_download_model,
            commands::transcription_cancel_download,
            commands::transcription_remove_model,
            commands::show_main_window,
            commands::open_privacy_settings,
            commands::transcription_permissions,
            commands::transcription_request_permission,
            commands::mcp_set_enabled,
            commands::mcp_status,
            commands::mcp_regenerate_token,
            commands::mcp_client_config,
            commands::check_for_updates,
            commands::install_update,
            commands::weather,
            commands::restart_app,
            commands::hide_window,
            control::cli_pending,
            control::install_cli,
            control::uninstall_cli,
            control::cli_status,
        ])
        .build(tauri::generate_context!())
        .expect("error while building nodio")
        .run(|app, event| {
            // Clicking the Dock icon shows the window again after it was closed (hidden).
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                control::bring_to_front(app);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}

fn remember_geometry(window: &tauri::Window, state: &AppState) {
    if window.is_fullscreen().unwrap_or(false)
        || window.is_minimized().unwrap_or(false)
        || window.is_maximized().unwrap_or(false)
    {
        return;
    }
    let (Ok(scale), Ok(pos), Ok(size)) = (
        window.scale_factor(),
        window.outer_position(),
        window.inner_size(),
    ) else {
        return;
    };
    let pos = pos.to_logical::<i32>(scale);
    let size = size.to_logical::<u32>(scale);
    if let Ok(mut c) = state.config.lock() {
        c.window.x = Some(pos.x);
        c.window.y = Some(pos.y);
        c.window.width = size.width;
        c.window.height = size.height;
    }
}

/// `nodio-img://localhost/<path>`: image files inside the workspace only (SPEC §4.4, §11.5).
fn serve_image(app: &tauri::AppHandle, uri_path: &str) -> Response<Vec<u8>> {
    let not_found = || {
        Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Vec::new())
            .unwrap_or_default()
    };
    let rel = percent_encoding::percent_decode_str(uri_path.trim_start_matches('/'))
        .decode_utf8_lossy()
        .into_owned();
    if !nodio_core::images::is_image_path(&rel) {
        return not_found();
    }
    let Ok(ws) = app.state::<AppState>().ws() else {
        return not_found();
    };
    let Ok(path) = fs_ops::resolve(&ws.root, &rel) else {
        return not_found();
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return not_found();
    };
    let ext = rel.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "heic" => "image/heic",
        _ => "application/octet-stream",
    };
    let mut b = Response::builder()
        .header("Content-Type", mime)
        .header("Cache-Control", "no-cache");
    if ext == "svg" {
        // SVGs never run scripts (SPEC §4.4): served under a CSP that forbids them.
        b = b.header(
            "Content-Security-Policy",
            "default-src 'none'; style-src 'unsafe-inline'; img-src data:",
        );
    }
    b.body(bytes).unwrap_or_else(|_| not_found())
}
