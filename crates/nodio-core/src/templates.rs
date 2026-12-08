//! Note templates and daily notes (SPEC §4.8): a template is an ordinary note in the templates
//! folder; creating a note from it fills in a few placeholders.

/// Values for a template's placeholders.
pub struct Vars<'a> {
    /// `{{date}}`: `YYYY-MM-DD`.
    pub date: &'a str,
    /// `{{time}}`: `HH:MM` (24-hour).
    pub time: &'a str,
    /// `{{title}}`: the new note's title (empty for a note named later).
    pub title: &'a str,
}

/// The template's text with `{{date}}`, `{{time}}` and `{{title}}` filled in (spaces inside the
/// braces allowed, case-insensitive). Other `{{…}}` stay as written.
pub fn expand(template: &str, vars: &Vars) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        let Some(close) = after.find("}}") else {
            out.push_str(&rest[open..]);
            return out;
        };
        let value = match after[..close].trim().to_ascii_lowercase().as_str() {
            "date" => Some(vars.date),
            "time" => Some(vars.time),
            "title" => Some(vars.title),
            _ => None,
        };
        match value {
            Some(v) => out.push_str(v),
            None => out.push_str(&rest[open..open + 2 + close + 2]),
        }
        rest = &after[close + 2..];
    }
    out.push_str(rest);
    out
}

/// Whether `date` is a `YYYY-MM-DD` date (the daily note's file name).
pub fn is_date(date: &str) -> bool {
    let b = date.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// The text of a new daily note: the template filled in, or a `# date` heading without one.
pub fn daily_text(template: Option<&str>, date: &str, time: &str) -> String {
    let vars = Vars {
        date,
        time,
        title: date,
    };
    template.map_or_else(|| format!("# {date}\n\n"), |t| expand(t, &vars))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VARS: Vars = Vars {
        date: "2026-12-08",
        time: "09:05",
        title: "Standup",
    };

    #[test]
    fn fills_in_placeholders() {
        assert_eq!(
            expand(
                "# {{title}}\n{{ Date }} at {{time}} {{other}} {{date",
                &VARS
            ),
            "# Standup\n2026-12-08 at 09:05 {{other}} {{date"
        );
        assert_eq!(expand("no placeholders", &VARS), "no placeholders");
    }

    #[test]
    fn daily_notes_default_to_a_date_heading() {
        assert_eq!(daily_text(None, "2026-12-08", "09:05"), "# 2026-12-08\n\n");
        assert_eq!(
            daily_text(
                Some("# {{title}}\n\n## Tasks\n- [ ] \n"),
                "2026-12-08",
                "09:05"
            ),
            "# 2026-12-08\n\n## Tasks\n- [ ] \n"
        );
    }

    #[test]
    fn dates() {
        assert!(is_date("2026-12-08"));
        assert!(!is_date("2026-1-08"));
        assert!(!is_date("../../etc"));
    }
}
