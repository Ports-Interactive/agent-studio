//! Copy and Run belong only to complete Markdown blocks. Rendering a fence
//! while streaming is fine. Its last command may still be changing.
use super::Shell;
use gpui_kit::base::text::CodeBlock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Actions {
    pub copy: bool,
    pub run: Option<Shell>,
}

pub(super) fn actions(block: &CodeBlock, source: &str) -> Actions {
    let Some(raw) = block.span.and_then(|s| source.get(s.start..s.end)) else {
        return Actions::default();
    };
    policy(raw, &block.code(), block.lang().as_deref())
}

fn policy(raw: &str, code: &str, label: Option<&str>) -> Actions {
    let plain = Actions {
        copy: true,
        run: None,
    };
    if raw.starts_with("    ") || raw.starts_with('\t') {
        return if label.is_none() {
            plain
        } else {
            Actions::default()
        };
    }
    let line = raw.trim_start_matches(' ');
    let Some(marker @ ('`' | '~')) = line.chars().next() else {
        return Actions::default();
    };
    let width = line.bytes().take_while(|b| *b == marker as u8).count();
    if width < 3 {
        return Actions::default();
    }
    let Some((open, rest)) = line.split_once('\n') else {
        return Actions::default();
    };
    let close = rest
        .trim_end()
        .rsplit_once('\n')
        .map_or(rest.trim_end(), |(_, end)| end);
    // The mdast start may be inside a block quote or nested list. A quote's
    // marker still prefixes the closing line in the original source.
    let marks = close.trim_start_matches([' ', '\t', '>']);
    if marks.len() < width || !marks.bytes().all(|b| b == marker as u8) {
        return Actions::default();
    }
    // A deeper-indented line looking like a close may be part of the code.
    // Do the extra count only for ambiguous closing lines.
    if close.len() - marks.len() >= 4 || close.trim_start().starts_with('>') {
        let source_lines = rest.trim_end().bytes().filter(|b| *b == b'\n').count();
        let code_lines = if code.is_empty() {
            0
        } else {
            1 + code.bytes().filter(|b| *b == b'\n').count()
        };
        if code_lines > source_lines {
            return Actions::default();
        }
    }
    let Some(raw_label) = open[width..].split_whitespace().next() else {
        return plain;
    };
    // An entity or escape that happens to decode into a shell label is not
    // an explicit request for that language. Preserve Copy in this case.
    if !label.is_some_and(|l| raw_label.eq_ignore_ascii_case(l)) || code.trim().is_empty() {
        return plain;
    }
    Actions {
        copy: true,
        run: Shell::for_label(raw_label),
    }
}

#[cfg(test)]
mod tests {
    use super::{Actions, Shell, policy};

    #[test]
    fn never_acts_on_an_open_fence() {
        for raw in [
            "```",
            "```bash",
            "```bash\nnpm te",
            "````bash\ncode\n```",
            "```bash\ncode\n~~~",
            "```bash\ncode\n``` not a close",
            "```bash\ncode\n    ```",
            "~~~sh\nls\n> ~~~",
        ] {
            let code = raw.split_once('\n').map_or("", |(_, b)| b);
            assert_eq!(policy(raw, code, Some("bash")), Actions::default(), "{raw}");
        }
    }
    #[test]
    fn actions_follow_the_actual_source_fence() {
        for raw in [
            "```bash\nnpm test\n```",
            "```bash\nnpm test\n```\n",
            "   ````bash sample.sh\r\nnpm test\r\n   ````",
            "~~~Bash\nnpm test\n~~~~",
            "```bash\n> npm test\n> ```",
            "```bash\n    npm test\n    ```",
        ] {
            assert_eq!(
                policy(raw, "npm test", Some("bash")),
                Actions {
                    copy: true,
                    run: Some(Shell::Posix)
                },
                "{raw}"
            );
        }
        for (raw, label) in [
            ("```\n```", None),
            ("    indented code", None),
            ("```b&#97;sh\nnpm test\n```", Some("bash")),
            ("```cmd\nnpm test\n```", Some("bash")),
            ("```console\nnpm test\n```", Some("console")),
        ] {
            assert_eq!(
                policy(raw, "npm test", label),
                Actions {
                    copy: true,
                    run: None
                }
            );
        }
        assert!(policy("~~~sh\n\n~~~", "", Some("sh")).run.is_none());
    }
}
