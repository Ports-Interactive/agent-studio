//! Offsets and syntax only. Source stays in the requesting view and the
//! anonymous worker. All addresses in this private Wasm protocol are u32.
use super::raw;

pub(super) fn packet(text: &str, language: &str) -> Vec<u32> {
    let (rows, widest) = raw::line_index(text);
    let roles = raw::ranges(text, language);
    let mut words = Vec::with_capacity(4 + rows.len() + roles.len() * 3);
    words.extend([
        raw::WIRE,
        text.len() as u32,
        rows.len() as u32,
        widest as u32,
    ]);
    words.extend(rows.into_iter().map(|offset| offset as u32));
    for (span, tint) in roles {
        words.extend([span.start as u32, span.end as u32, tint as u32]);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_offsets_and_roles_cross_the_return_path() {
        let value = "<p>沿岸</p>\r\n\t\n";
        let packet = packet(value, "html");
        assert_eq!(&packet[..8], &[raw::WIRE, 17, 4, 0, 0, 15, 17, 17]);
        assert_eq!((packet.len() - 8) / 3, 2);
    }
}
