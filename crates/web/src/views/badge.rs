//! Shields-style SVG badges: a grey label on the left, a coloured value on
//! the right, such as `uptime 30d | 99.95%`.
//!
//! No font is embedded, so text widths are estimated from Verdana's (the
//! font badges name first) and each text is fitted to its estimate with
//! `textLength`: a badge never cuts or overflows its text, whatever font the
//! viewer substitutes. Geometry is computed in tenths of a pixel and drawn
//! under `scale(.1)`, as shields.io does, so every coordinate is an integer.

use std::borrow::Cow;

use maud::{Markup, html};

const SVG_NS: &str = "http://www.w3.org/2000/svg";

/// Space on each side of a text, in tenths of a pixel.
const PAD: u32 = 50;

/// A badge's value colour (the shields.io palette).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    /// Up, or uptime of at least 99.9%.
    BrightGreen,
    /// Uptime of at least 99%.
    Green,
    /// Degraded, or uptime of at least 95%.
    Yellow,
    /// Uptime of at least 90%.
    Orange,
    /// Down, or uptime below 90%.
    Red,
    /// Neutral information: maintenance, response time.
    Blue,
    /// No data, or paused.
    Grey,
}

impl Color {
    const fn hex(self) -> &'static str {
        match self {
            Self::BrightGreen => "#4c1",
            Self::Green => "#97ca00",
            Self::Yellow => "#dfb317",
            Self::Orange => "#fe7d37",
            Self::Red => "#e05d44",
            Self::Blue => "#007ec6",
            Self::Grey => "#9f9f9f",
        }
    }

    /// The colour of an uptime percentage.
    #[must_use]
    pub fn of_uptime(percent: f64) -> Self {
        match percent {
            p if p >= 99.9 => Self::BrightGreen,
            p if p >= 99.0 => Self::Green,
            p if p >= 95.0 => Self::Yellow,
            p if p >= 90.0 => Self::Orange,
            _ => Self::Red,
        }
    }
}

/// The badge `label | value`, with `value` on `color`. Both texts are
/// escaped, and characters XML 1.0 forbids (such as most control
/// characters) are dropped, so any monitor name is safe to show.
#[must_use]
pub fn badge(label: &str, value: &str, color: Color) -> Markup {
    let (label, value) = (xml_chars(label), xml_chars(value));
    let (label, value) = (label.as_ref(), value.as_ref());
    let (label_text, value_text) = (text_width(label), text_width(value));
    let label_w = label_text.saturating_add(PAD.saturating_mul(2));
    let value_w = value_text.saturating_add(PAD.saturating_mul(2));
    let width = label_w.saturating_add(value_w);
    let label_x = label_w / 2;
    let value_x = label_w.saturating_add(value_w / 2);
    let px = |tenths: u32| tenths / 10;
    html! {
        svg xmlns=(SVG_NS) width=(px(width)) height="20" role="img"
            aria-label={ (label) ": " (value) } {
            title { (label) ": " (value) }
            linearGradient id="s" x2="0" y2="100%" {
                stop offset="0" stop-color="#bbb" stop-opacity=".1" {}
                stop offset="1" stop-opacity=".1" {}
            }
            clipPath id="r" {
                rect width=(px(width)) height="20" rx="3" fill="#fff" {}
            }
            g clip-path="url(#r)" {
                rect width=(px(label_w)) height="20" fill="#555" {}
                rect x=(px(label_w)) width=(px(value_w)) height="20" fill=(color.hex()) {}
                rect width=(px(width)) height="20" fill="url(#s)" {}
            }
            g fill="#fff" text-anchor="middle"
                font-family="Verdana,Geneva,DejaVu Sans,sans-serif"
                text-rendering="geometricPrecision" font-size="110" {
                (shadowed(label, label_x, label_text))
                (shadowed(value, value_x, value_text))
            }
        }
    }
}

/// `text` without the characters XML 1.0 does not allow, which would make
/// the SVG ill-formed even when escaped.
fn xml_chars(text: &str) -> Cow<'_, str> {
    let allowed = |c: char| {
        matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}')
            || u32::from(c) >= 0x1_0000
    };
    if text.chars().all(allowed) {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(text.chars().filter(|&c| allowed(c)).collect())
    }
}

/// `text` centred on `x`, over a one-pixel drop shadow.
fn shadowed(text: &str, x: u32, length: u32) -> Markup {
    html! {
        text aria-hidden="true" x=(x) y="150" fill="#010101" fill-opacity=".3"
            transform="scale(.1)" textLength=(length) { (text) }
        text x=(x) y="140" transform="scale(.1)" textLength=(length) { (text) }
    }
}

/// The width of `text` in 11px Verdana, in tenths of a pixel, rounded up to
/// a whole pixel. An estimate per character class, close enough for
/// `textLength` to fit the text without visibly squeezing it.
fn text_width(text: &str) -> u32 {
    let tenths = text.chars().map(char_width).fold(0_u32, u32::saturating_add);
    tenths.div_ceil(10).saturating_mul(10)
}

fn char_width(c: char) -> u32 {
    match c {
        'i' | 'j' | 'l' | '\'' | '|' | '.' | ',' | ':' | ';' | '!' => 33,
        'f' | 't' | 'r' | 'I' | '(' | ')' | '[' | ']' | ' ' | '/' | '-' => 43,
        'm' | 'w' | 'M' | 'W' | '%' | '@' => 100,
        '0'..='9' => 70,
        'a'..='z' => 66,
        'A'..='Z' => 75,
        // Wide scripts (CJK and the like) start around U+1100.
        c if u32::from(c) >= 0x1100 => 110,
        _ => 75,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(label: &str, value: &str, color: Color) -> String {
        let svg = badge(label, value, color).into_string();
        roxmltree::Document::parse(&svg).unwrap_or_else(|e| panic!("not XML: {e}\n{svg}"));
        svg.replace("><", ">\n<")
    }

    #[test]
    fn badge_status_up() {
        insta::assert_snapshot!(svg("api", "up", Color::BrightGreen));
    }

    #[test]
    fn badge_uptime() {
        insta::assert_snapshot!(svg("uptime 30d", "99.95%", Color::BrightGreen));
    }

    #[test]
    fn badge_response() {
        insta::assert_snapshot!(svg("avg response 24h", "123 ms", Color::Blue));
    }

    #[test]
    fn badge_escapes_its_texts() {
        let svg = svg("<script>&", "\"down\"", Color::Red);
        assert!(!svg.contains("<script>"), "{svg}");
        insta::assert_snapshot!(svg);
    }

    #[test]
    fn badge_drops_characters_xml_forbids() {
        let svg = svg("api\u{000B}edge\u{0}\u{FFFF}", "up", Color::BrightGreen);
        assert!(svg.contains("apiedge"), "{svg}");
        assert_eq!(xml_chars("api-edge 監視 \u{1F600}"), "api-edge 監視 \u{1F600}");
    }

    #[test]
    fn uptime_colours_follow_thresholds() {
        let colours = [100.0, 99.9, 99.5, 96.0, 92.0, 50.0].map(Color::of_uptime);
        assert_eq!(
            colours,
            [
                Color::BrightGreen,
                Color::BrightGreen,
                Color::Green,
                Color::Yellow,
                Color::Orange,
                Color::Red,
            ]
        );
    }

    #[test]
    fn text_widths_round_up_to_whole_pixels() {
        assert_eq!(text_width(""), 0);
        assert_eq!(text_width("up"), 140);
        assert_eq!(text_width("il"), 70);
        assert_eq!(text_width("監視"), 220);
    }
}
