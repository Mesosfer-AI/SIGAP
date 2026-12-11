use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

static HTML_SANITIZER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| {
    let mut builder = ammonia::Builder::default();
    builder.rm_generic_attributes(["lang"]);
    builder
});

static PLAIN_TEXT_SANITIZER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| {
    let mut builder = ammonia::Builder::new();
    builder
        .tags(HashSet::from([
            "br",
            "hr",
            "p",
            "div",
            "li",
            "tr",
            "td",
            "th",
            "blockquote",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
        ]))
        .generic_attributes(HashSet::new())
        .tag_attributes(HashMap::new());
    builder
});

static BLOCK_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"</?(?:br|hr|p|div|li|tr|blockquote|h[1-6])>").expect("block tag regex is valid")
});

static CELL_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"</?(?:td|th)>").expect("cell tag regex is valid"));

/// Sanitizes untrusted MAGMA HTML (including MS Word markup) and decodes safe
/// typographic entities without unescaping `<` or `>`, preventing XSS bypasses.
pub fn decode_and_sanitize_html(raw: &str) -> String {
    let cleaned = HTML_SANITIZER.clean(raw).to_string();
    decode_typographic_entities(&cleaned).trim().to_string()
}

/// Converts MAGMA HTML payloads into clean, trimmed UTF-8 plain text with block
/// breaks preserved as newlines and all HTML entities decoded.
pub fn html_to_plain_text(raw: &str) -> String {
    let sanitized = PLAIN_TEXT_SANITIZER.clean(raw).to_string();
    let with_breaks = BLOCK_TAG_RE.replace_all(&sanitized, "\n");
    let with_cells = CELL_TAG_RE.replace_all(&with_breaks, " ");
    let decoded = html_escape::decode_html_entities(&with_cells);
    normalize_whitespace(&decoded)
}

fn decode_typographic_entities(html: &str) -> String {
    html.replace("&deg;", "°")
        .replace("&ndash;", "–")
        .replace("&mdash;", "—")
        .replace("&emsp;", " ")
        .replace("&nbsp;", " ")
        .replace(['\u{00A0}', '\u{2003}'], " ")
}

fn normalize_whitespace(text: &str) -> String {
    text.lines()
        .filter_map(|line| {
            // split_whitespace normalizes \u{00A0} (nbsp) and \u{2003} (emsp) into ASCII spaces.
            let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
            (!collapsed.is_empty()).then_some(collapsed)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::{decode_and_sanitize_html, html_to_plain_text};

    #[test]
    fn sanitizes_ms_word_markup_and_decodes_typographic_entities() {
        let raw = r#"<p class="MsoNormal" style="text-align: justify;"><span lang="IN">&emsp;&emsp;Anak Krakatau &ndash; 2026</span></p>"#;

        let html = decode_and_sanitize_html(raw);
        assert_eq!(html, "<p><span>  Anak Krakatau – 2026</span></p>");
        assert!(!html.contains("MsoNormal"));
        assert!(!html.contains("style="));
        assert!(!html.contains("lang="));
        assert!(!html.contains("&emsp;"));
        assert!(!html.contains("&ndash;"));

        let text = html_to_plain_text(raw);
        assert_eq!(text, "Anak Krakatau – 2026");
    }

    #[test]
    fn decodes_climatology_degree_entity_and_trims() {
        let raw = "Suhu udara sekitar 25.0-31.0&deg;C. ";

        assert_eq!(
            decode_and_sanitize_html(raw),
            "Suhu udara sekitar 25.0-31.0°C."
        );
        assert_eq!(html_to_plain_text(raw), "Suhu udara sekitar 25.0-31.0°C.");
    }

    #[test]
    fn strips_xss_scripts_handlers_and_keeps_escaped_tags_safe() {
        let xss = r#"<script>alert(1)</script><p onclick="evil()">Safe</p>"#;
        assert_eq!(decode_and_sanitize_html(xss), "<p>Safe</p>");
        assert_eq!(html_to_plain_text(xss), "Safe");

        let encoded_xss = "&lt;script&gt;alert(1)&lt;/script&gt;";
        let sanitized = decode_and_sanitize_html(encoded_xss);
        assert_eq!(sanitized, "&lt;script&gt;alert(1)&lt;/script&gt;");
        assert!(!sanitized.contains("<script>"));
    }

    #[test]
    fn preserves_block_breaks_and_collapses_whitespace_in_plain_text() {
        let raw = concat!(
            r#"<p style="text-align: justify;">&emsp;&emsp;a.n Menteri ESDM,</p>"#,
            "\r\n",
            r#"<p>&nbsp;</p>"#,
            r#"<div><strong>Plt. Kepala Badan Geologi</strong><br />Lana&nbsp;Saria</div>"#,
            r#"<ul><li>Zona&mdash;1</li><li>Zona &amp; 2</li></ul>"#,
        );

        let text = html_to_plain_text(raw);
        assert_eq!(
            text,
            "a.n Menteri ESDM,\nPlt. Kepala Badan Geologi\nLana Saria\nZona—1\nZona & 2"
        );
    }

    #[test]
    fn handles_nbsp_mdash_and_style_blocks_in_sanitized_html() {
        let raw = "<style>body{display:none}</style><p>A&nbsp;&mdash;&nbsp;B</p>";
        assert_eq!(decode_and_sanitize_html(raw), "<p>A — B</p>");
        assert_eq!(html_to_plain_text(raw), "A — B");
    }

    #[test]
    fn handles_empty_and_whitespace_only_inputs() {
        assert_eq!(decode_and_sanitize_html(""), "");
        assert_eq!(decode_and_sanitize_html("  &nbsp;&emsp;  "), "");
        assert_eq!(html_to_plain_text(""), "");
        assert_eq!(html_to_plain_text("<p>&nbsp;</p><br/>"), "");
    }

    #[test]
    fn sanitizes_attributes_with_angle_brackets_and_preserves_literal_text() {
        assert_eq!(
            html_to_plain_text(r#"<br title="1 > 2"><p>Safe</p>"#),
            "Safe"
        );
        assert_eq!(html_to_plain_text("x < /p> y"), "x < /p> y");
    }

    #[test]
    fn separates_opening_blocks_unclosed_paragraphs_and_table_cells() {
        assert_eq!(
            html_to_plain_text("<strong>Rekomendasi</strong><ul><li>Radius 3 km</li></ul>"),
            "Rekomendasi\nRadius 3 km"
        );
        assert_eq!(html_to_plain_text("<p>First<p>Second"), "First\nSecond");
        assert_eq!(
            html_to_plain_text("<table><tr><td>Radius</td><td>5 km</td></tr></table>"),
            "Radius 5 km"
        );
    }
}
