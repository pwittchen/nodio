use std::io::{BufRead, Write};

fn main() {
    let stdout = std::io::stdout();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let req: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
        let text = req["text"].as_str().unwrap_or("");
        let out = if req["cmd"] == "format_tables" {
            let skip = req["skipLine"].as_u64().map(|n| n as usize);
            serde_json::to_string(&nodio_core::tables::format_tables(text, skip))
        } else {
            let path = req["path"].as_str().unwrap_or("");
            let groups: Vec<(String, String)> = serde_json::from_value(req["groups"].clone()).unwrap_or_default();
            let opts = nodio_core::RenderOptions { note_path: path, groups: &groups, ..Default::default() };
            serde_json::to_string(&nodio_core::render(text, &opts))
        };
        let mut o = stdout.lock();
        let _ = writeln!(o, "{}", out.unwrap_or_default());
        let _ = o.flush();
    }
}
