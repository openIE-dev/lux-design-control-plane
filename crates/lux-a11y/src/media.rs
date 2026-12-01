//! Media accessibility checks — images, video, and audio.
//!
//! Validates that images have appropriate alt text, videos have captions,
//! and audio content has transcripts.

use crate::audit::{A11yIssue, Severity};

/// Check images for accessibility issues.
///
/// Detects: missing alt attributes, decorative images without `role="presentation"`,
/// and low-quality alt text (filename-like or "image of" prefixes).
pub fn check_images(html: &str) -> Vec<A11yIssue> {
    let mut issues = Vec::new();
    let lower = html.to_lowercase();
    let mut pos = 0;

    while let Some(start) = lower[pos..].find("<img") {
        let abs = pos + start;
        if let Some(end) = lower[abs..].find('>') {
            let tag = &lower[abs..abs + end + 1];

            if !tag.contains("alt=") {
                issues.push(A11yIssue {
                    rule_id: "img-missing-alt".into(),
                    severity: Severity::Critical,
                    element: extract_tag_snippet(html, abs, abs + end + 1),
                    message: "Image is missing alt attribute".into(),
                    suggestion: "Add an alt attribute describing the image content, or alt=\"\" for decorative images".into(),
                    wcag_criterion: "1.1.1".into(),
                });
            } else {
                // Check for empty alt without role="presentation"
                if (tag.contains(r#"alt="""#) || tag.contains("alt=''"))
                    && !tag.contains(r#"role="presentation"#)
                    && !tag.contains(r#"role="none"#)
                {
                    issues.push(A11yIssue {
                        rule_id: "img-decorative-no-role".into(),
                        severity: Severity::Minor,
                        element: extract_tag_snippet(html, abs, abs + end + 1),
                        message: "Decorative image has empty alt but no role=\"presentation\""
                            .into(),
                        suggestion: "Add role=\"presentation\" to indicate the image is decorative"
                            .into(),
                        wcag_criterion: "1.1.1".into(),
                    });
                }

                // Check for low-quality alt text
                if let Some(alt) = extract_attr(tag, "alt=")
                    && is_low_quality_alt(&alt)
                {
                    issues.push(A11yIssue {
                        rule_id: "img-alt-quality".into(),
                        severity: Severity::Moderate,
                        element: extract_tag_snippet(html, abs, abs + end + 1),
                        message: format!("Image alt text appears low quality: \"{}\"", alt),
                        suggestion: "Use descriptive alt text that conveys the image's meaning"
                            .into(),
                        wcag_criterion: "1.1.1".into(),
                    });
                }
            }
            pos = abs + end + 1;
        } else {
            break;
        }
    }

    issues
}

/// Check video elements for captions and audio descriptions.
pub fn check_video(html: &str) -> Vec<A11yIssue> {
    let mut issues = Vec::new();
    let lower = html.to_lowercase();

    if !lower.contains("<video") {
        return issues;
    }

    if !lower.contains("<track") || !lower.contains(r#"kind="captions"#) {
        issues.push(A11yIssue {
            rule_id: "video-missing-captions".into(),
            severity: Severity::Critical,
            element: "<video>".into(),
            message: "Video element is missing captions track".into(),
            suggestion:
                r#"Add <track kind="captions" src="..." srclang="en"> inside the <video> element"#
                    .into(),
            wcag_criterion: "1.2.2".into(),
        });
    }

    if !lower.contains(r#"kind="descriptions"#) {
        issues.push(A11yIssue {
            rule_id: "video-missing-audio-description".into(),
            severity: Severity::Moderate,
            element: "<video>".into(),
            message: "Video element is missing audio description track".into(),
            suggestion: r#"Add <track kind="descriptions" src="..."> for audio descriptions"#
                .into(),
            wcag_criterion: "1.2.5".into(),
        });
    }

    issues
}

/// Check audio elements for transcripts.
pub fn check_audio(html: &str) -> Vec<A11yIssue> {
    let mut issues = Vec::new();
    let lower = html.to_lowercase();

    if !lower.contains("<audio") {
        return issues;
    }

    // Look for a transcript link or element near the audio
    let has_transcript = lower.contains("transcript") || lower.contains(r#"kind="captions"#);
    if !has_transcript {
        issues.push(A11yIssue {
            rule_id: "audio-missing-transcript".into(),
            severity: Severity::Serious,
            element: "<audio>".into(),
            message: "Audio element has no associated transcript".into(),
            suggestion: "Provide a text transcript of the audio content".into(),
            wcag_criterion: "1.2.1".into(),
        });
    }

    issues
}

fn extract_tag_snippet(html: &str, start: usize, end: usize) -> String {
    let end = end.min(html.len());
    let snippet = &html[start..end];
    if snippet.len() > 80 {
        // Round down to the nearest char boundary so the slice never lands
        // mid multi-byte UTF-8 char (e.g. emoji or accented letter at byte 80).
        let mut cut = 80;
        while cut > 0 && !snippet.is_char_boundary(cut) {
            cut -= 1;
        }
        format!("{}...", &snippet[..cut])
    } else {
        snippet.to_string()
    }
}

fn extract_attr(tag: &str, attr_prefix: &str) -> Option<String> {
    if let Some(idx) = tag.find(attr_prefix) {
        let after = &tag[idx + attr_prefix.len()..];
        let quote = after.chars().next()?;
        if quote == '"' || quote == '\'' {
            let rest = &after[1..];
            if let Some(end) = rest.find(quote) {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

fn is_low_quality_alt(alt: &str) -> bool {
    let lower = alt.to_lowercase();
    if lower.starts_with("image of ")
        || lower.starts_with("picture of ")
        || lower.starts_with("photo of ")
    {
        return true;
    }
    // Filename-like: contains extension
    if lower.ends_with(".jpg")
        || lower.ends_with(".png")
        || lower.ends_with(".gif")
        || lower.ends_with(".webp")
    {
        return true;
    }
    // Very short non-empty alt
    if !alt.is_empty() && alt.len() < 3 {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_with_good_alt() {
        let html = r#"<img src="cat.jpg" alt="A fluffy orange cat sitting on a windowsill">"#;
        assert!(check_images(html).is_empty());
    }

    #[test]
    fn images_missing_alt() {
        let html = r#"<img src="cat.jpg">"#;
        let issues = check_images(html);
        assert!(issues.iter().any(|i| i.rule_id == "img-missing-alt"));
    }

    #[test]
    fn images_low_quality_alt() {
        let html = r#"<img src="cat.jpg" alt="image of cat">"#;
        let issues = check_images(html);
        assert!(issues.iter().any(|i| i.rule_id == "img-alt-quality"));
    }

    #[test]
    fn images_filename_alt() {
        let html = r#"<img src="cat.jpg" alt="DSC_1234.jpg">"#;
        let issues = check_images(html);
        assert!(issues.iter().any(|i| i.rule_id == "img-alt-quality"));
    }

    #[test]
    fn video_with_captions() {
        let html = r#"<video src="v.mp4"><track kind="captions" src="c.vtt" srclang="en"><track kind="descriptions" src="d.vtt"></video>"#;
        assert!(check_video(html).is_empty());
    }

    #[test]
    fn video_missing_captions() {
        let html = r#"<video src="v.mp4"></video>"#;
        let issues = check_video(html);
        assert!(issues.iter().any(|i| i.rule_id == "video-missing-captions"));
    }

    #[test]
    fn audio_with_transcript() {
        let html = r#"<audio src="a.mp3"></audio><a href="transcript.html">Transcript</a>"#;
        assert!(check_audio(html).is_empty());
    }

    #[test]
    fn audio_missing_transcript() {
        let html = r#"<audio src="a.mp3"></audio>"#;
        let issues = check_audio(html);
        assert!(
            issues
                .iter()
                .any(|i| i.rule_id == "audio-missing-transcript")
        );
    }
}
