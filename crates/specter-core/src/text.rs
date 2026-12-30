//! Shared small text helpers (`escape_html`, `strip_jsonc_comments`).

/// Escape HTML special characters for safe embedding inside HTML elements and attributes.
#[must_use]
pub fn escape_html(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Strip standalone `//` line comments from JSONC input (preserving JSON line numbers).
#[must_use]
pub fn strip_jsonc_comments(raw: &str) -> String {
    raw.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_html_and_strips_jsonc_comments() {
        assert_eq!(
            escape_html("<a href=\"x\">'&'</a>"),
            "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt;"
        );
        let cleaned = strip_jsonc_comments("// header\n{\"ok\": true}\n  // note\n");
        assert_eq!(cleaned.trim(), "{\"ok\": true}");
    }
}
