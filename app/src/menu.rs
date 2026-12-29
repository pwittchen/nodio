//! The macOS menu bar. Items emit `menu` events whose payload is a palette command id
//! (see `ui/lib/commands.ts`); the UI runs the command. Standard Edit items are native so
//! copy / paste / undo work in the web view.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Runtime};

fn item<R: Runtime>(
    app: &AppHandle<R>,
    id: &str,
    text: &str,
    accel: Option<&str>,
) -> tauri::Result<MenuItem<R>> {
    MenuItem::with_id(app, id, text, true, accel)
}

pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let sep = || PredefinedMenuItem::separator(app);
    // Install or Uninstall, whichever applies now (`control::refresh` rebuilds the menu).
    let (cli_id, cli_label) = crate::control::menu_item();
    let app_menu = Submenu::with_items(
        app,
        "nodio",
        true,
        &[
            // Not `PredefinedMenuItem::about`: the UI shows its own About panel, like kayet.
            &item(app, "about", "About nodio", None)?,
            &item(app, "check_for_updates", "Check for Updates…", None)?,
            &item(app, cli_id, cli_label, None)?,
            &sep()?,
            &item(app, "settings", "Settings…", Some("CmdOrCtrl+,"))?,
            &sep()?,
            &PredefinedMenuItem::services(app, None)?,
            &sep()?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &sep()?,
            &PredefinedMenuItem::quit(app, None)?,
        ],
    )?;
    let file = Submenu::with_items(
        app,
        "File",
        true,
        &[
            &item(app, "new_note", "New Note", Some("CmdOrCtrl+N"))?,
            &item(app, "new_spreadsheet", "New Sheet", None)?,
            &item(app, "new_presentation", "New Slides", None)?,
            &item(app, "new_folder", "New Folder", Some("CmdOrCtrl+Shift+N"))?,
            &item(
                app,
                "daily_note",
                "Open Today’s Note",
                Some("CmdOrCtrl+Shift+T"),
            )?,
            &item(app, "new_from_template", "New Note from Template…", None)?,
            &sep()?,
            &item(app, "quick_open", "Open Note…", Some("CmdOrCtrl+P"))?,
            &item(
                app,
                "open_workspace",
                "Open Workspace…",
                Some("CmdOrCtrl+Shift+O"),
            )?,
            &sep()?,
            &item(app, "save", "Save", Some("CmdOrCtrl+S"))?,
            &item(app, "close_note", "Close Note", Some("CmdOrCtrl+W"))?,
            &sep()?,
            &item(app, "export_html", "Export as HTML…", None)?,
            &item(app, "export_pdf", "Export as PDF…", None)?,
            &item(app, "export_csv", "Export Table as CSV…", None)?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &sep()?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
            &sep()?,
            &item(app, "find", "Find…", Some("CmdOrCtrl+F"))?,
            &item(app, "replace", "Find and Replace…", Some("CmdOrCtrl+Alt+F"))?,
            &item(
                app,
                "search",
                "Search All Notes…",
                Some("CmdOrCtrl+Shift+F"),
            )?,
        ],
    )?;
    let insert = Submenu::with_items(
        app,
        "Insert",
        true,
        &[
            &item(app, "insert_image", "Image…", None)?,
            &item(app, "insert_table", "Table", Some("CmdOrCtrl+Alt+T"))?,
            &item(app, "insert_chart", "Chart", None)?,
            &item(app, "insert_emoji", "Emoji…", None)?,
        ],
    )?;
    let view = Submenu::with_items(
        app,
        "View",
        true,
        &[
            &item(
                app,
                "command_palette",
                "Command Palette…",
                Some("CmdOrCtrl+K"),
            )?,
            &sep()?,
            &item(app, "home", "Home", Some("CmdOrCtrl+Shift+H"))?,
            &item(app, "library", "Library", Some("CmdOrCtrl+Shift+Y"))?,
            &sep()?,
            &item(app, "toggle_sidebar", "Sidebar", Some("CmdOrCtrl+\\"))?,
            &item(
                app,
                "toggle_note_panel",
                "Note Panel",
                Some("CmdOrCtrl+Alt+\\"),
            )?,
            &item(app, "toggle_preview", "Preview", Some("CmdOrCtrl+Shift+P"))?,
            &item(app, "read_mode", "Toggle Editor", Some("CmdOrCtrl+E"))?,
            &item(app, "toggle_line_wrapping", "Wrap Lines", None)?,
            &item(app, "toggle_editor_width", "Editor Full Width", None)?,
            &item(app, "toggle_preview_width", "Preview Full Width", None)?,
            &item(app, "focus_mode", "Focus Mode", Some("CmdOrCtrl+Shift+J"))?,
            &item(app, "zen_mode", "Zen Mode", None)?,
            &item(app, "toggle_presentation", "Presentation", None)?,
            &sep()?,
            &item(
                app,
                "switch_appearance",
                "Switch Appearance…",
                Some("CmdOrCtrl+Shift+L"),
            )?,
            &sep()?,
            &item(app, "zoom_in", "Zoom In", Some("CmdOrCtrl+="))?,
            &item(app, "zoom_out", "Zoom Out", Some("CmdOrCtrl+-"))?,
            &item(app, "zoom_reset", "Actual Size", Some("CmdOrCtrl+0"))?,
            &sep()?,
            &PredefinedMenuItem::fullscreen(app, None)?,
        ],
    )?;
    // Calculations on the selected cells of a spreadsheet note (SPEC §8.11).
    let sheet = Submenu::with_items(
        app,
        "Sheet",
        true,
        &[
            &item(app, "sheet_sum", "Sum", None)?,
            &item(app, "sheet_average", "Average", None)?,
            &item(app, "sheet_min", "Min", None)?,
            &item(app, "sheet_max", "Max", None)?,
            &item(app, "sheet_median", "Median", None)?,
            &item(app, "sheet_product", "Product", None)?,
            &item(app, "sheet_count", "Count Numbers", None)?,
            &item(app, "sheet_counta", "Count Non-Empty", None)?,
            &sep()?,
            &item(app, "sheet_share", "Percent of Total", None)?,
            &item(app, "sheet_running", "Running Total", None)?,
            &item(app, "sheet_change", "Difference from Previous", None)?,
            &sep()?,
            &item(app, "sheet_percent", "Increase / Decrease by %…", None)?,
            &item(app, "sheet_multiply", "Multiply by…", None)?,
            &item(app, "sheet_round", "Round to 2 Decimals", None)?,
        ],
    )?;
    let go = Submenu::with_items(
        app,
        "Go",
        true,
        &[
            &item(app, "back", "Back", Some("CmdOrCtrl+["))?,
            &item(app, "forward", "Forward", Some("CmdOrCtrl+]"))?,
            &sep()?,
            &item(
                app,
                "go_to_heading",
                "Go to Heading…",
                Some("CmdOrCtrl+Shift+R"),
            )?,
        ],
    )?;
    let window = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
            &sep()?,
            &PredefinedMenuItem::close_window(app, None)?,
        ],
    )?;
    Menu::with_items(
        app,
        &[
            &app_menu, &file, &edit, &insert, &sheet, &view, &go, &window,
        ],
    )
}
