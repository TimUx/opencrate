// SPDX-License-Identifier: GPL-3.0-or-later
//! Small helpers for writing XML by hand (the exporters control the exact layout).

use std::borrow::Cow;

/// Escapes an attribute value. Characters that are invalid in XML 1.0 are dropped; tabs and
/// line breaks are written as character references so they survive attribute normalisation.
pub(crate) fn attr(s: &str) -> Cow<'_, str> {
    if !s
        .chars()
        .any(|c| matches!(c, '&' | '<' | '>' | '"' | '\'') || (c as u32) < 0x20 || is_invalid(c))
    {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            c if (c as u32) < 0x20 || is_invalid(c) => {}
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

fn is_invalid(c: char) -> bool {
    matches!(c as u32, 0xFFFE | 0xFFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_attributes() {
        assert_eq!(attr("plain"), "plain");
        assert_eq!(attr("A & B <\"x\">"), "A &amp; B &lt;&quot;x&quot;&gt;");
        assert_eq!(attr("a\nb\u{1}c"), "a&#10;bc");
    }
}
