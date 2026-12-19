//! A worker never receives the viewer or profile. Verify the private index
//! format, yielding between large batches so a hidden pane can cancel.
use super::{SourceSyntax, Tint, raw};

const INKS: [Tint; 7] = [
    Tint::Comment,
    Tint::Keyword,
    Tint::String,
    Tint::Number,
    Tint::Title,
    Tint::Type,
    Tint::Deletion,
];

impl SourceSyntax {
    pub(crate) async fn unpack(
        text: &str,
        data: &[u32],
        mut pause: impl AsyncFnMut(),
    ) -> Option<(Self, Vec<usize>, usize)> {
        let &[version, bytes, count, widest] = data.first_chunk::<4>()?;
        let count = count as usize;
        let widest = widest as usize;
        if version != raw::WIRE || text.len() != bytes as usize || count < 2 || widest >= count - 1
        {
            return None;
        }
        let (lines, tokens) = data[4..].split_at_checked(count)?;
        let (spans, tail) = tokens.as_chunks::<3>();
        if lines[0] != 0 || lines[count - 1] != bytes || !tail.is_empty() {
            return None;
        }
        let mut rows = Vec::with_capacity(count);
        let mut previous = 0;
        for (n, chunk) in lines.chunks(32 * 1024).enumerate() {
            if n > 0 {
                pause().await;
            }
            for &line in chunk {
                let at = line as usize;
                if at < previous || at > text.len() {
                    return None;
                }
                if !rows.is_empty() {
                    let final_offset = rows.len() + 1 == count;
                    if !final_offset && (at == previous || text.as_bytes()[at - 1] != b'\n') {
                        return None;
                    }
                    if final_offset && (at == previous) != (text.is_empty() || text.ends_with('\n'))
                    {
                        return None;
                    }
                }
                rows.push(at);
                previous = at;
            }
        }

        let mut result = Vec::with_capacity(spans.len());
        let mut end = 0;
        for (n, chunk) in spans.chunks(16 * 1024).enumerate() {
            if n > 0 {
                pause().await;
            }
            for &[a, b, role] in chunk {
                let span = a as usize..b as usize;
                if span.start < end || span.is_empty() || text.get(span.clone()).is_none() {
                    return None;
                }
                end = span.end;
                result.push((span, *INKS.get(role as usize)?));
            }
        }
        Some((Self(result), rows, widest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prose::syntax::encode::packet;
    use std::{
        pin::pin,
        task::{Context, Poll, Waker},
    };
    fn run<F: Future>(f: F) -> F::Output {
        let Poll::Ready(done) = pin!(f).poll(&mut Context::from_waker(Waker::noop())) else {
            panic!("The test's no-op pause never suspends")
        };
        done
    }
    #[test]
    fn worker_and_desktop_line_and_style_maps_match() {
        let large = "  <text>漢字</text>\r\n\t\n".repeat(36000);
        for text in ["", "\n", "é", "<!-- x\n\n-->", "<svg>\n</svg>\n", &large] {
            let mut pauses = 0;
            let out = packet(text, "svg");
            let result = run(SourceSyntax::unpack(text, &out, async || pauses += 1)).unwrap();
            let expected = SourceSyntax::index(text, "svg");
            assert_eq!(result.0.0, expected.0.0);
            assert_eq!((result.1, result.2), (expected.1, expected.2));
            if text == large {
                assert!(pauses > 2);
            }
        }
    }

    #[test]
    fn damaged_or_stale_wire_indexes_are_rejected() {
        let text = "<p>🎠</p>\r\n\t\n";
        let good = packet(text, "html");
        let reject =
            |words: &[u32]| assert!(run(SourceSyntax::unpack(text, words, async || {})).is_none());
        for i in [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10] {
            let mut bad = good.clone();
            bad[i] = u32::MAX;
            reject(&bad);
        }
        reject(&good[..3]);
        reject(&good[..good.len() - 1]);
        let mut invalid = good.clone();
        invalid[9] = 4; // Inside the UTF-8 sequence.
        reject(&invalid);
        let mut offset = good.clone();
        offset[5] = 0;
        reject(&offset);
    }
}
