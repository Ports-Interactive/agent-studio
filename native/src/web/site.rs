//! Where the links of a site's page go, as in 1.x's claude.ai panes (src-tauri/src/claude_pages.rs).

/// Where a link opens.
#[derive(Debug, PartialEq, Eq)]
enum Destination {
    /// In the page: the site, and every page it signs in through.
    Page,
    /// In the browser, or the mail or phone app.
    Outside,
    /// Nowhere: files, scripts and the browser's own pages.
    Nowhere,
}

fn destination(address: &str) -> Destination {
    let scheme = address.split_once(':').map(|(scheme, _)| scheme);
    match scheme.map(str::to_ascii_lowercase).as_deref() {
        Some("https") => Destination::Page,
        Some("http" | "mailto" | "tel") => Destination::Outside,
        _ => Destination::Nowhere,
    }
}

/// Whether the page itself goes to `address`.
pub fn goes(address: &str) -> bool {
    destination(address) == Destination::Page
}

/// Opens what the page does not go to where it belongs, and nothing else.
pub fn open_outside(address: &str) {
    if destination(address) != Destination::Nowhere {
        let _ = open::that_detached(address);
    }
}

/// Whether a window the page opens on a click stays in its session. Continue with Google takes the
/// result from the window it opens through `window.opener`, which one in the browser does not have.
pub fn signs_in(address: &str) -> bool {
    address
        .parse::<url::Url>()
        .is_ok_and(|url| url.scheme() == "https" && url.host_str() == Some("accounts.google.com"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_stays_on_https_and_leaves_what_is_not_the_webs() {
        assert!(goes("https://claude.ai/artifact/x") && goes("HTTPS://accounts.google.com/"));
        for outside in [
            "http://example.com",
            "mailto:someone@example.com",
            "tel:123",
        ] {
            assert_eq!(destination(outside), Destination::Outside);
        }
        for nowhere in [
            "file:///C:/",
            "javascript:alert(1)",
            "edge://settings",
            "nothing",
        ] {
            assert_eq!(destination(nowhere), Destination::Nowhere);
        }
    }

    #[test]
    fn only_googles_sign_in_keeps_its_window() {
        assert!(signs_in("https://accounts.google.com/gsi/select?x=1"));
        for other in [
            "http://accounts.google.com/",
            "https://accounts.google.com.example.com/",
            "https://example.com/accounts.google.com",
        ] {
            assert!(!signs_in(other), "{other}");
        }
    }
}
