//! HTML / PDF export (SPEC §8.8): the rendered note with computed values and charts, images
//! embedded as `data:` URIs, light theme, no app chrome. PDF goes through the web view's print
//! operation (the UI puts the export HTML into its print container first).

use std::fmt::Write as _;
use std::path::Path;

use base64::Engine as _;
use tauri::WebviewWindow;

use nodio_core::markdown::{self, ImageMode, RenderOptions, escape};

use crate::config::Config;

const EXPORT_CSS: &str = r#"
:root { color-scheme: light; }
body { margin: 0; background: var(--bg); color: var(--text);
  font: 15px/1.6 -apple-system, BlinkMacSystemFont, "SF Pro Text", "Helvetica Neue", sans-serif; }
main { max-width: 72ch; margin: 48px auto; padding: 0 24px; }
h1, h2, h3, h4 { line-height: 1.25; margin: 1.6em 0 0.6em; }
h1 { font-size: 1.9em; } h2 { font-size: 1.45em; } h3 { font-size: 1.2em; }
a { color: var(--accent); text-decoration: none; }
code { font: 0.9em ui-monospace, "SF Mono", Menlo, monospace; background: var(--bg-sidebar); padding: 0.1em 0.3em; border-radius: 4px; }
pre { background: var(--bg-sidebar); padding: 12px 14px; border-radius: 6px; overflow-x: auto; }
pre code { background: none; padding: 0; }
blockquote { margin: 0; padding: 0 1em; color: var(--text-muted); border-left: 3px solid var(--border); }
img { max-width: 100%; }
mark { background: color-mix(in srgb, var(--warning) 25%, transparent); color: inherit; border-radius: 2px; padding: 0 1px; }
hr { border: 0; border-top: 1px solid var(--border); }
ul li.task { list-style: none; margin-left: -1.3em; }
li.task.done { color: var(--text-muted); text-decoration: line-through; }
input[type=checkbox] { accent-color: var(--accent); }
.nodio-table { overflow-x: auto; margin: 1em 0; }
table { border-collapse: collapse; font-variant-numeric: tabular-nums; }
th, td { border: 1px solid var(--border); padding: 4px 10px; }
th { font-weight: 600; text-align: left; }
td.num { text-align: right; }
tr.summary td { font-weight: 500; border-top: 2px solid var(--border); }
.sheet-error { color: var(--negative); font-size: 0.85em; }
.cell-bar { display: inline-block; width: 60px; height: 6px; border-radius: 3px; background: var(--border); vertical-align: middle; margin-right: 6px; }
.cell-bar-fill { display: block; height: 100%; border-radius: 3px; background: var(--accent); }
.callout { border-left: 3px solid var(--accent); padding: 0.2em 1em; margin: 1em 0; }
.callout-title { font-weight: 600; margin: 0.4em 0; }
.callout-warning, .callout-caution { border-color: var(--warning); }
.nodio-chart-block { margin: 1em 0; }
.nodio-chart .grid, .nodio-chart .axis { stroke: var(--border); }
.nodio-chart .label, .nodio-chart .legend text { fill: var(--text-muted); }
.nodio-chart .title { fill: var(--text); font-weight: 600; }
.nodio-chart .slice { stroke: var(--bg); }
.nodio-chart-error { color: var(--text-muted); border: 1px solid var(--border); border-radius: 6px; padding: 8px 12px; }
.footnote-definition { font-size: 0.9em; color: var(--text-muted); }
@media print { main { margin: 0; max-width: none; } }
"#;

fn series_css() -> String {
    (1..=8).fold(String::new(), |mut css, i| {
        let _ = writeln!(
            css,
            ".c{i}.fill{{fill:var(--chart-{i})}} .c{i}.stroke{{stroke:var(--chart-{i});fill:none}}"
        );
        css
    })
}

fn mime(path: &str) -> &'static str {
    match path
        .rsplit('.')
        .next()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

/// A standalone HTML document for a note.
pub fn html_document(root: &Path, cfg: &Config, text: &str, note_path: &str) -> String {
    let embed = |rel: &str| -> Option<String> {
        let p = crate::fs_ops::resolve(root, rel).ok()?;
        let bytes = std::fs::read(p).ok()?;
        Some(format!(
            "data:{};base64,{}",
            mime(rel),
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ))
    };
    let opts = RenderOptions {
        locale: cfg.sheets.locale(),
        inline_formulas: cfg.sheets.inline_formulas,
        note_path,
        images: ImageMode::Custom(&embed),
        groups: &[],
    };
    let r = markdown::render(text, &opts);
    let (light, _) = crate::commands::builtin_theme();
    let mut vars: Vec<String> = light.iter().map(|(k, v)| format!("--{k}:{v};")).collect();
    vars.sort();
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>:root{{{}}}{EXPORT_CSS}{}</style>\n</head>\n<body>\n<main class=\"markdown-body\">\n{}\n</main>\n</body>\n</html>\n",
        escape(&r.title),
        vars.join(""),
        series_css(),
        r.html
    )
}

/// Runs the web view's print operation with the print panel ("Save as PDF").
pub fn print(window: &WebviewWindow) -> Result<(), String> {
    window
        .with_webview(|webview| {
            #[cfg(target_os = "macos")]
            mac::print(&webview);
            #[cfg(not(target_os = "macos"))]
            let _ = webview;
        })
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2_app_kit::{NSPrintInfo, NSWindow};
    use objc2_web_kit::WKWebView;

    /// Page margins in points (0.75in).
    const MARGIN: f64 = 54.0;

    pub fn print(webview: &tauri::webview::PlatformWebview) {
        // SAFETY: Tauri hands out the window's live WKWebView and NSWindow on the main thread.
        let (webview, window) = unsafe {
            (
                &*webview.inner().cast::<WKWebView>(),
                &*webview.ns_window().cast::<NSWindow>(),
            )
        };
        let info = NSPrintInfo::sharedPrintInfo();
        info.setTopMargin(MARGIN);
        info.setBottomMargin(MARGIN);
        info.setLeftMargin(MARGIN);
        info.setRightMargin(MARGIN);
        info.setHorizontallyCentered(false);
        info.setVerticallyCentered(false);
        // SAFETY: called on the main thread with a valid print info.
        let operation = unsafe { webview.printOperationWithPrintInfo(&info) };
        operation.setShowsPrintPanel(true);
        operation.setShowsProgressPanel(true);
        if let Some(view) = operation.view() {
            view.setFrame(webview.bounds());
        }
        // SAFETY: no delegate; runs as a sheet on the main window.
        unsafe {
            operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
                window,
                None,
                None,
                std::ptr::null_mut(),
            );
        }
    }
}
