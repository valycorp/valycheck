//! Pieces of down reasons that several checks share: how an address is
//! named, and how text the server chose is bounded before it is quoted.

/// `host` and `port` as a down reason names them: `host:port`, with an
/// IPv6 literal in brackets (`[::1]:6379`) so the port cannot be read as
/// the address's last group.
pub(crate) fn address(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// `text` cut to at most `limit` bytes at a character boundary, and marked
/// with `…` when cut, so a reason never passes a shortened quote off as
/// whole.
pub(crate) fn cut(text: &str, limit: usize) -> String {
    match text.get(..text.floor_char_boundary(limit)) {
        Some(kept) if kept.len() < text.len() => format!("{kept}…"),
        _ => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ipv6_literal_is_bracketed() {
        assert_eq!(address("::1", 6379), "[::1]:6379");
        assert_eq!(address("2001:db8::1", 161), "[2001:db8::1]:161");
    }

    #[test]
    fn a_name_or_ipv4_address_is_written_as_is() {
        assert_eq!(address("example.com", 25), "example.com:25");
        assert_eq!(address("192.0.2.1", 80), "192.0.2.1:80");
        assert_eq!(address("[::1]", 80), "[::1]:80");
    }

    #[test]
    fn text_within_the_limit_is_quoted_whole() {
        assert_eq!(cut("short", 5), "short");
        assert_eq!(cut("", 0), "");
    }

    #[test]
    fn longer_text_is_cut_at_a_character_boundary_and_marked() {
        assert_eq!(cut("abcdef", 3), "abc…");
        // `é` is two bytes: a limit inside it keeps the characters before.
        assert_eq!(cut("éé", 3), "é…");
        assert_eq!(cut("é", 1), "…");
    }
}
