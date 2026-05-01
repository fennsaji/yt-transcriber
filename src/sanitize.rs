use sanitize_filename::{sanitize_with_options, Options};

const MAX_BYTES: usize = 200;   // leave room for .txt + OS overhead

/// Convert a YouTube video title into a valid cross-platform filename.
/// Preserves Unicode (Hindi, Malayalam, etc.) — only strips truly illegal chars.
pub fn safe_filename(title: &str) -> String {
    let mut s = sanitize_with_options(title, Options {
        truncate: true,
        windows: true,          // also strips Windows reserved names (CON, NUL, etc.)
        replacement: "_",
    });

    // Windows silently strips trailing dots/spaces — pre-empt collisions
    while s.ends_with(' ') || s.ends_with('.') { s.pop(); }

    // Truncate by bytes, not characters, to stay within NTFS 255-byte limit
    if s.len() > MAX_BYTES {
        let mut end = MAX_BYTES;
        while !s.is_char_boundary(end) { end -= 1; }
        s.truncate(end);
    }

    if s.is_empty() { "untitled".into() } else { s }
}

/// Strip SRT formatting — remove sequence numbers, timestamps, and blank lines.
/// Returns plain text with one line per subtitle cue.
pub fn strip_srt(srt: &str) -> String {
    let mut lines = Vec::new();
    for line in srt.lines() {
        let trimmed = line.trim();
        // Skip blank lines
        if trimmed.is_empty() { continue; }
        // Skip sequence numbers (pure digits)
        if trimmed.chars().all(|c| c.is_ascii_digit()) { continue; }
        // Skip timestamp lines (contain " --> ")
        if trimmed.contains(" --> ") { continue; }
        lines.push(trimmed);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unicode_preserved() {
        let t = safe_filename("भजन: यीशु मेरा राजा है");
        assert!(t.contains("यीशु"), "Hindi should be preserved");
    }

    #[test]
    fn test_illegal_chars_stripped() {
        let t = safe_filename("My/File:Name?");
        assert!(!t.contains('/') && !t.contains(':'));
    }

    #[test]
    fn test_empty_fallback() {
        assert_eq!(safe_filename(""), "untitled");
    }

    #[test]
    fn test_strip_srt() {
        let srt = "1\n00:00:00,630 --> 00:00:09,269\n[സംഗീതം]\n\n2\n00:00:08,130 --> 00:00:10,650\nഎന്തായാലും\n\n";
        let plain = strip_srt(srt);
        assert_eq!(plain, "[സംഗീതം]\nഎന്തായാലും");
        assert!(!plain.contains("-->"));
    }
}
