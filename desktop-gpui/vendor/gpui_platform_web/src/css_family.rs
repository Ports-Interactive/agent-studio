//! Opt in to a browser text stack without granting the page font-file
//! access. A caller supplies an ordinary loaded family for line metrics,
//! a system stack, and optionally an already available CSS family.
//! Internal selectors never reach the DOM or device settings.

/// Internal wire format: .Canvas/<stack>/<metrics face>/<optional face>.
pub const PREFIX: &str = ".Canvas/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CssFace<'a> {
    pub basis: &'a str,
    kind: &'a str,
    name: &'a str,
}

impl<'a> CssFace<'a> {
    pub fn parse(selector: &'a str) -> Option<Self> {
        let rest = selector.strip_prefix(PREFIX)?;
        let (kind, rest) = rest.split_once('/')?;
        if !matches!(kind, "sans" | "mono" | "serif") {
            return None;
        }
        let (basis, name) = rest.split_once('/')?;
        (!basis.is_empty() && basis != ".Canvas").then_some(Self { basis, kind, name })
    }

    pub fn monospace(self) -> bool {
        self.kind == "mono"
    }

    pub fn stack(self) -> String {
        let generic = if self.monospace() {
            "ui-monospace,'Cascadia Code','SF Mono',Menlo,Consolas,monospace"
        } else if self.kind == "serif" {
            "ui-serif,'Iowan Old Style',Georgia,Cambria,'Times New Roman',serif"
        } else {
            "ui-sans-serif,system-ui,-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif"
        };
        if self.name.is_empty() {
            return generic.into();
        }
        // The stack may also be used inside an embedded document. Escape
        // string terminators, control characters and the end of a style tag.
        use std::fmt::Write as _;
        let mut out = String::from("\"");
        for c in self.name.chars() {
            if c.is_control() || matches!(c, '"' | '\\' | '<' | '>') {
                write!(&mut out, "\\{:x} ", c as u32).unwrap();
            } else {
                out.push(c);
            }
        }
        out.push_str("\",");
        out.push_str(generic);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_stacks_are_css_requests() {
        for name in [
            "Geist",
            ".SystemUIFont",
            ".Canvas",
            ".Canvas/sans",
            ".Canvas/unlisted/Geist/",
            ".Canvas/sans//Arial",
            ".Canvas/sans/.Canvas/Arial",
        ] {
            assert!(CssFace::parse(name).is_none(), "{name}");
        }
        let ui = CssFace::parse(".Canvas/sans/Geist/").unwrap();
        assert_eq!(ui.basis, "Geist");
        assert!(ui.stack().contains("system-ui"));
        let code = CssFace::parse(".Canvas/mono/Geist Mono/").unwrap();
        assert!(code.monospace());
        assert!(code.stack().ends_with(",monospace"));
        let serif = CssFace::parse(".Canvas/serif/Geist/").unwrap();
        assert!(serif.stack().contains("Georgia"));
        assert!(serif.stack().ends_with(",serif"));
    }

    #[test]
    fn one_named_family_cannot_supply_css_or_end_a_style_tag() {
        let family = CssFace::parse(".Canvas/sans/Geist/A/b\"\\\n</style>").unwrap();
        let stack = family.stack();
        assert!(stack.starts_with("\"A/b\\22 \\5c \\a \\3c /style\\3e \","));
        assert!(!stack.contains("</style>"));
    }
}
