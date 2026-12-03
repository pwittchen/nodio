//! The `ammonia` policy for preview HTML (SPEC §8.1, §11.5).
//!
//! Chart / sparkline SVG never goes through here: the renderer leaves an empty placeholder
//! `<span class="nodio-slot" data-slot="…">` and substitutes its own trusted SVG afterwards.

use std::sync::LazyLock;

static SANITIZER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| {
    let mut b = ammonia::Builder::default();
    b.add_tags([
        "input", "span", "div", "sup", "sub", "del", "details", "summary", "mark", "kbd",
    ])
    .add_generic_attributes([
        "class",
        "title",
        "data-line",
        "data-end",
        "data-table",
        "data-row",
        "data-col",
        "data-chart",
        "data-group",
        "data-group-col",
        "data-slot",
        "data-value",
        "data-note",
        "data-href",
        "style",
        "id",
    ])
    .add_tag_attributes("input", ["type", "checked"])
    .add_tag_attributes("img", ["width", "height"])
    .add_tag_attributes("ol", ["start"])
    .add_url_schemes(["nodio-img", "data"])
    .attribute_filter(|element, attribute, value| match (element, attribute) {
        ("input", "type") if value != "checkbox" => None,
        (_, "style") if !allowed_style(value) => None,
        (_, "id") if !value.starts_with("fn-") => None,
        _ => Some(value.into()),
    });
    b
});

/// Only the inline styles the renderer writes: column alignment and progress bar widths.
fn allowed_style(v: &str) -> bool {
    let v = v.trim().trim_end_matches(';');
    if let Some(a) = v.strip_prefix("text-align:") {
        return matches!(a.trim(), "left" | "right" | "center");
    }
    if let Some(w) = v
        .strip_prefix("width:")
        .and_then(|w| w.trim().strip_suffix('%'))
    {
        return w.parse::<f64>().is_ok();
    }
    false
}

pub fn clean(html: &str) -> String {
    SANITIZER.clean(html).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_scripts_and_handlers() {
        let out = clean(
            "<p onclick=\"x()\">a<script>alert(1)</script></p><img src=\"javascript:x\"><a href=\"javascript:y\">l</a>",
        );
        assert!(!out.contains("script"));
        assert!(!out.contains("onclick"));
        assert!(!out.contains("javascript"));
    }

    #[test]
    fn keeps_app_markup() {
        let html = "<li class=\"task\" data-line=\"3\"><input type=\"checkbox\" class=\"task-box\" data-line=\"3\" checked> a</li>\
                    <td style=\"text-align:right\" data-row=\"0\" data-col=\"1\">1</td>\
                    <span class=\"cell-bar-fill\" style=\"width:42.5%\"></span>\
                    <img src=\"nodio-img://localhost/a/.img/x.png\">\
                    <span class=\"nodio-slot\" data-slot=\"ab-0\"></span>";
        let out = clean(html);
        assert!(out.contains("class=\"task-box\""));
        assert!(out.contains("checked"));
        assert!(out.contains("style=\"width:42.5%\""));
        assert!(out.contains("nodio-img://localhost/a/.img/x.png"));
        assert!(out.contains("<span class=\"nodio-slot\" data-slot=\"ab-0\"></span>"));
    }

    #[test]
    fn filters_styles_and_inputs() {
        let out = clean(
            "<span style=\"background:url(x)\">a</span><input type=\"text\"><div id=\"evil\"></div>",
        );
        assert!(!out.contains("background"));
        assert!(!out.contains("type=\"text\""));
        assert!(!out.contains("evil"));
    }

    #[test]
    fn removes_comments() {
        assert!(!clean("<!-- nodio:table id=x --><p>a</p>").contains("nodio:table"));
    }
}
