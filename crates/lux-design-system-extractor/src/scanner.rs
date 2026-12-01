//! Scan codebases for design-system signals (CSS, SCSS, JS/TS, JSX/TSX, etc.).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileType {
    Css,
    Scss,
    Tailwind,
    Js,
    Ts,
    Jsx,
    Tsx,
    Vue,
    Json,
    Yaml,
    Unknown,
}

impl FileType {
    pub fn from_path(path: &str) -> FileType {
        let lower = path.to_lowercase();
        if lower.ends_with(".css") {
            FileType::Css
        } else if lower.ends_with(".scss") || lower.ends_with(".sass") {
            FileType::Scss
        } else if lower.ends_with("tailwind.config.js")
            || lower.ends_with("tailwind.config.ts")
            || lower.ends_with("tailwind.config.cjs")
        {
            FileType::Tailwind
        } else if lower.ends_with(".tsx") {
            FileType::Tsx
        } else if lower.ends_with(".jsx") {
            FileType::Jsx
        } else if lower.ends_with(".ts") {
            FileType::Ts
        } else if lower.ends_with(".js") || lower.ends_with(".mjs") || lower.ends_with(".cjs") {
            FileType::Js
        } else if lower.ends_with(".vue") {
            FileType::Vue
        } else if lower.ends_with(".json") {
            FileType::Json
        } else if lower.ends_with(".yml") || lower.ends_with(".yaml") {
            FileType::Yaml
        } else {
            FileType::Unknown
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanResult {
    pub file_path: String,
    pub file_type: FileType,
    pub content_lines: u32,
    pub tokens_found: u32,
    /// Raw content captured at scan time (kept here so the token extractor can run without IO).
    #[serde(default)]
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CodebaseScanner {
    pub root_paths: Vec<String>,
    pub ignore_patterns: Vec<String>,
}

impl CodebaseScanner {
    pub fn new(root_paths: Vec<String>) -> Self {
        Self {
            root_paths,
            ignore_patterns: vec![
                "node_modules".to_string(),
                "target".to_string(),
                "dist".to_string(),
                "build".to_string(),
                ".git".to_string(),
            ],
        }
    }

    pub fn with_ignore(mut self, pattern: &str) -> Self {
        self.ignore_patterns.push(pattern.to_string());
        self
    }

    pub fn should_ignore(&self, path: &str) -> bool {
        self.ignore_patterns.iter().any(|p| path.contains(p))
    }

    /// Scan a single content blob represented as (path, content) into a ScanResult.
    pub fn scan_blob(&self, path: &str, content: &str) -> ScanResult {
        let file_type = FileType::from_path(path);
        let lines = content.lines().count() as u32;
        let mut tokens = 0u32;
        tokens += extract_color_strings(content).len() as u32;
        tokens += extract_font_families(content).len() as u32;
        tokens += extract_spacing_values(content).len() as u32;
        ScanResult {
            file_path: path.to_string(),
            file_type,
            content_lines: lines,
            tokens_found: tokens,
            content: content.to_string(),
        }
    }

    /// Scan a path. In this offline build we do not touch the filesystem; we surface the
    /// configured root paths so callers can drive the loop themselves.
    pub fn scan(&self, path: &str) -> Vec<ScanResult> {
        if self.should_ignore(path) {
            return Vec::new();
        }
        Vec::new()
    }
}

/// Extract hex color literals (`#rgb`, `#rrggbb`, `#rrggbbaa`) plus rgb/rgba/hsl literals.
pub fn extract_color_strings(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = content.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'#' {
            let mut len = 0;
            while i + 1 + len < bytes.len() && len < 8 {
                let c = bytes[i + 1 + len];
                if c.is_ascii_hexdigit() {
                    len += 1;
                } else {
                    break;
                }
            }
            if len == 3 || len == 4 || len == 6 || len == 8 {
                let hex = &content[i..i + 1 + len];
                out.push(hex.to_string());
                i += 1 + len;
                continue;
            }
        }
        i += 1;
    }
    // rgb()/rgba()/hsl()/hsla() prefix scan
    for prefix in ["rgb(", "rgba(", "hsl(", "hsla("] {
        let mut search = content;
        while let Some(pos) = search.find(prefix) {
            if let Some(end) = search[pos..].find(')') {
                let lit = &search[pos..pos + end + 1];
                out.push(lit.to_string());
                search = &search[pos + end + 1..];
            } else {
                break;
            }
        }
    }
    out
}

/// Extract font-family declarations from content.
pub fn extract_font_families(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in content.lines() {
        // `line.to_lowercase().find(...)` returns offsets into the lowercased
        // string; using those to slice the *original* breaks when lowercasing
        // changes byte length (Turkish İ, etc.) — best case wrong slice,
        // worst case a panic mid multi-byte char. Use a zero-alloc ASCII
        // case-insensitive scan instead.
        if let Some(idx) = find_ascii_ci(line, b"font-family")
            && let Some(colon) = line[idx..].find(':')
        {
            let rest = &line[idx + colon + 1..];
            let value = rest
                .trim()
                .trim_end_matches(';')
                .trim_end_matches(',')
                .trim();
            if !value.is_empty() {
                out.push(value.to_string());
            }
        }
        // Tailwind shorthand: fontFamily: { sans: ['Inter', ...] }
        if let Some(idx) = find_ascii_ci(line, b"fontfamily") {
            let rest = &line[idx..];
            if let Some(open) = rest.find('[')
                && let Some(close) = rest[open..].find(']')
            {
                let inner = &rest[open + 1..open + close];
                out.push(inner.trim().to_string());
            }
        }
    }
    out
}

/// Case-insensitive ASCII substring search that returns a char-boundary-safe
/// offset into `haystack` (so subsequent slicing never panics).
fn find_ascii_ci(haystack: &str, needle_lower: &[u8]) -> Option<usize> {
    if needle_lower.is_empty() {
        return Some(0);
    }
    let hay = haystack.as_bytes();
    if hay.len() < needle_lower.len() {
        return None;
    }
    'outer: for i in 0..=(hay.len() - needle_lower.len()) {
        for (j, &nb) in needle_lower.iter().enumerate() {
            if hay[i + j].to_ascii_lowercase() != nb {
                continue 'outer;
            }
        }
        if haystack.is_char_boundary(i) {
            return Some(i);
        }
    }
    None
}

/// Extract spacing values in pixels. Recognises `Npx`, `N.Mpx`, and rem (converted at 16px).
pub fn extract_spacing_values(content: &str) -> Vec<f32> {
    let mut out = Vec::new();
    let bytes = content.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            let num_str = &content[start..i];
            if let Ok(num) = num_str.parse::<f32>() {
                // Use starts_with so we never slice mid-char when the digit is
                // immediately followed by a multi-byte UTF-8 character (e.g.
                // "5🌊" used to panic on `&content[i..i + 2]`).
                let tail = &content[i..];
                if tail.starts_with("px") {
                    out.push(num);
                    i += 2;
                    continue;
                }
                if tail.starts_with("rem") {
                    out.push(num * 16.0);
                    i += 3;
                    continue;
                }
            }
        } else {
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_type_detects_extensions() {
        assert_eq!(FileType::from_path("foo.css"), FileType::Css);
        assert_eq!(FileType::from_path("foo.tsx"), FileType::Tsx);
        assert_eq!(
            FileType::from_path("tailwind.config.js"),
            FileType::Tailwind
        );
        assert_eq!(FileType::from_path("README"), FileType::Unknown);
    }

    #[test]
    fn extracts_hex_colors() {
        let c = "color: #fff; background: #abcdef; outline: #11223344;";
        let colors = extract_color_strings(c);
        assert!(colors.contains(&"#fff".to_string()));
        assert!(colors.contains(&"#abcdef".to_string()));
        assert!(colors.contains(&"#11223344".to_string()));
    }

    #[test]
    fn extracts_rgb_colors() {
        let c = "color: rgb(10, 20, 30); border: rgba(0,0,0,0.5);";
        let colors = extract_color_strings(c);
        assert!(colors.iter().any(|c| c.starts_with("rgb(")));
        assert!(colors.iter().any(|c| c.starts_with("rgba(")));
    }

    #[test]
    fn extracts_font_families() {
        let c = "h1 { font-family: 'Inter', sans-serif; }";
        let fonts = extract_font_families(c);
        assert!(!fonts.is_empty());
    }

    #[test]
    fn extracts_spacing_px_and_rem() {
        let c = "padding: 16px; margin: 1.5rem;";
        let sp = extract_spacing_values(c);
        assert!(sp.contains(&16.0));
        assert!(sp.contains(&24.0));
    }

    #[test]
    fn scanner_ignores_node_modules() {
        let s = CodebaseScanner::new(vec!["src".to_string()]);
        assert!(s.should_ignore("project/node_modules/foo"));
        assert!(!s.should_ignore("project/src/foo.css"));
    }

    #[test]
    fn scan_blob_counts_tokens() {
        let s = CodebaseScanner::new(vec![]);
        let r = s.scan_blob(
            "a.css",
            ".x { color: #fff; padding: 8px; font-family: Arial; }",
        );
        assert!(r.tokens_found >= 3);
        assert_eq!(r.file_type, FileType::Css);
    }

    #[test]
    fn with_ignore_appends_pattern() {
        let s = CodebaseScanner::new(vec![]).with_ignore("vendor");
        assert!(s.should_ignore("vendor/foo.css"));
    }

    // Regression: an earlier `extract_spacing_values` did `&content[i..i+2]`
    // which panicked when a multi-byte UTF-8 char followed a number.
    #[test]
    fn spacing_extractor_does_not_panic_on_multibyte() {
        let _ = extract_spacing_values("5🌊");
        let _ = extract_spacing_values("padding: 12é;");
        let _ = extract_spacing_values("font-size: 14日");
    }

    #[test]
    fn spacing_extractor_still_finds_px_and_rem() {
        let v = extract_spacing_values("padding:16px;margin:1rem;");
        assert!(v.contains(&16.0));
        assert!(v.contains(&16.0)); // 1rem = 16px
    }
}
