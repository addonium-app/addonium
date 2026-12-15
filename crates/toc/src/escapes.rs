//! WoW UI escape sequences in TOC titles and notes.
//!
//! `|cAARRGGBB` / `|r` colour text, `|T…|t` embeds a texture, `|A…|a` an atlas icon,
//! `|n` is a newline, and `||` is a literal `|`. For display we drop the markup and keep the text.

/// Removes WoW escape codes, collapsing the whitespace they leave behind.
#[must_use]
pub fn strip_escapes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '|' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('|') => out.push('|'),
            Some('c' | 'C') => {
                // |cAARRGGBB: skip the 8 hex digits (fewer if the string ends early).
                for _ in 0..8 {
                    if chars.peek().is_some_and(char::is_ascii_hexdigit) {
                        chars.next();
                    }
                }
            }
            Some('T') => skip_until(&mut chars, 't'),
            Some('A') => skip_until(&mut chars, 'a'),
            Some('n') => out.push(' '),
            // |r and unknown escapes: drop the code, keep going.
            Some(_) | None => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Skips to just after the closing `|<end>`, or to the end of input.
fn skip_until(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, end: char) {
    while let Some(c) = chars.next() {
        if c == '|' && chars.peek() == Some(&end) {
            chars.next();
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_colours_textures_and_atlases() {
        assert_eq!(strip_escapes("|cff33ff99Fancy|r Addon"), "Fancy Addon");
        assert_eq!(
            strip_escapes(
                "|TInterface\\Icons\\INV_Misc_Gear_01:16|t Gear |A:raid-icon:12:12|a Thing"
            ),
            "Gear Thing"
        );
        assert_eq!(strip_escapes("A ||pipe|| B"), "A |pipe| B");
        assert_eq!(strip_escapes("Line|nbreak"), "Line break");
    }

    #[test]
    fn tolerates_truncated_or_odd_codes() {
        assert_eq!(strip_escapes("|cff12"), "");
        assert_eq!(strip_escapes("Unclosed |Ttexture"), "Unclosed");
        assert_eq!(strip_escapes("Trailing |"), "Trailing");
        assert_eq!(strip_escapes("|x unknown"), "unknown");
        assert_eq!(strip_escapes(""), "");
    }
}
