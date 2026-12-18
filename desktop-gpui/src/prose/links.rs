use super::icons;
use crate::appearance::*;
use gpui_kit::{
    base::{
        InlineElement, InlineRenderContext, MarkdownNode, MarkdownParseContext, MarkdownPlugin,
        markdown_ast::Node, text::Link,
    },
    component::tooltip::Tooltip,
    *,
};
use reqwest::Url;

#[derive(Debug, PartialEq, Eq)]
struct Site {
    href: String,
    origin: String,
}
fn site(href: &str) -> Option<Site> {
    let (scheme, rest) = href.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        || rest.is_empty()
        || rest.starts_with('/')
        || href.chars().any(|c| {
            c.is_control()
                || c == '\\'
                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
    {
        return None;
    }
    let url = Url::parse(href).ok()?;
    if url.host().is_none() || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    Some(Site {
        origin: url.origin().ascii_serialization(),
        href: url.into(),
    })
}

pub(super) fn web_link(href: &str) -> Option<String> {
    site(href).map(|page| page.href)
}

pub(super) fn address(href: &str) -> Option<String> {
    if let Some(page) = site(href) {
        return Some(page.href);
    }
    // Relative references and mail addresses keep their presentation.
    // Studio delegates only explicit HTTP(S) page opens to the OS.
    if !href.chars().any(char::is_control)
        && !href.starts_with("//")
        && !href.contains('\\')
        && (!href.contains(':')
            || href
                .get(..7)
                .is_some_and(|s| s.eq_ignore_ascii_case("mailto:")))
    {
        Some(href.to_owned())
    } else {
        None
    }
}

pub(super) fn filter(link: &Link, _: &App) -> Option<Link> {
    address(&link.url).map(|url| link.clone().url(url))
}

pub(super) fn open(href: &str, cx: &mut App) {
    let Some(page) = site(href) else {
        return;
    };
    #[cfg(not(target_family = "wasm"))]
    cx.open_url(&page.href);
    #[cfg(target_family = "wasm")]
    {
        use wasm_bindgen::prelude::*;
        #[wasm_bindgen]
        extern "C" {
            #[wasm_bindgen(catch,js_namespace=window,js_name=open)]
            fn open_external(url: &str, name: &str, options: &str) -> Result<JsValue, JsValue>;
        }
        let _ = cx;
        let _ = open_external(&page.href, "_blank", "noopener,noreferrer");
    }
}

struct Destination {
    page: Site,
    title: SharedString,
}
pub(super) struct SiteMark;
impl SiteMark {
    pub fn prefix(url: &str, node: &Node) -> Option<MarkdownNode> {
        let page = site(url)?;
        let label = node.to_string();
        let title = if label.is_empty() {
            page.href.clone()
        } else {
            label
        }
        .into();
        Some(MarkdownNode::new("site", Destination { page, title }))
    }
}
impl MarkdownPlugin for SiteMark {
    fn name(&self) -> &str {
        "site"
    }
    fn parse(&self, _: &Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        None
    }
    fn render_inline(
        &self,
        node: &MarkdownNode,
        ctx: &InlineRenderContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let Destination { page, title } = node.data::<Destination>()?;
        let side = ctx.font_size() * 1.02;
        let picture = match icons::mark(&page.origin, cx) {
            Some(mark) => img(mark)
                .size(side)
                .object_fit(ObjectFit::Contain)
                .rounded(radius(3.))
                .into_any_element(),
            None => icon("globe", 14., palette().accent_text)
                .size(side)
                .into_any_element(),
        };
        let href = page.href.clone();
        let tooltip = href.clone();
        let marker = div()
            .id(("site", node.source_range()?.start))
            .role(Role::Link)
            .aria_label(title.clone())
            .tab_index(0)
            .w(ctx.font_size() * 1.36)
            .h(side)
            .rounded(radius(4.))
            .cursor_pointer()
            .focus_visible(|d| d.bg(rgba(token_rgba("selection"))))
            .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                open(&href, cx);
            })
            .child(picture);
        Some(InlineElement::new(marker).with_baseline(ctx.font_size() * 0.86))
    }
}

#[cfg(test)]
mod tests {
    use super::site;

    #[test]
    fn only_absolute_web_addresses_get_external_activation_and_origin_marks() {
        let page = site("HTTPS://EXAMPLE.ORG:443/a?q=São%20Paulo#route").unwrap();
        assert_eq!(page.href, "https://example.org/a?q=S%C3%A3o%20Paulo#route");
        assert_eq!(page.origin, "https://example.org");
        assert_eq!(
            site("http://localhost:5173/page").unwrap().origin,
            "http://localhost:5173"
        );
        assert_eq!(
            site("https://[::1]:8443/test").unwrap().origin,
            "https://[::1]:8443"
        );
        for value in [
            "javascript:alert(1)",
            "data:text/html,example",
            "file:///readme",
            "mailto:a@example.org",
            "//example.org",
            "./notes.md",
            "HTTPS:/example.org",
            "https://user:secret@example.org/",
            "https://example.org\\@other.invalid",
            "http://",
            "https:///missing",
            "https://example.org/\r\n",
            "https://example.org/\u{202e}fake",
            "https://example.org:65536",
        ] {
            assert!(site(value).is_none(), "{value}");
        }
    }
}
