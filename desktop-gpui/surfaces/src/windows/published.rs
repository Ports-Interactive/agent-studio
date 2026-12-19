//! Published documents have no message bridge or host protocol. Follow
//! HTTPS inside the account's own profile. Only a gesture in a visible
//! page may ask the system to open another app or keep a login popup.
use crate::{
    core::{Command, Feedback, Session},
    request::web_url,
};
use std::{cell::Cell, rc::Rc};
use webview2_com::{
    Microsoft::Web::WebView2::Win32::{ICoreWebView2, ICoreWebView2NavigationCompletedEventArgs2},
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, take_pwstr,
};
use windows::core::{BOOL, Interface, PWSTR};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    Page,
    Popup,
    Outside,
    Denied,
}

fn app_link(value: &str) -> bool {
    let Some((scheme, body)) = value.split_once(':') else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("mailto") && !scheme.eq_ignore_ascii_case("tel") {
        return false;
    }
    !body.is_empty()
        && !body.starts_with("//")
        && !body.contains('\\')
        && !body.chars().any(|c| c.is_control() || c.is_whitespace())
        && !body.as_bytes().windows(3).any(|w| {
            w.eq_ignore_ascii_case(b"%0a") || w.eq_ignore_ascii_case(b"%0d") || w == b"%00"
        })
        && url::Url::parse(value).is_ok_and(|u| !u.path().is_empty())
}

pub(crate) fn external(value: &str) -> bool {
    web_url(value) || app_link(value)
}

pub(super) fn trusted_sign_in(url: &str) -> bool {
    web_url(url)
        && url::Url::parse(url).is_ok_and(|link| {
            link.scheme() == "https"
                && link.host_str() == Some("accounts.google.com")
                && link.port().is_none()
        })
}

fn destination(url: &str, popup: bool, clicked: bool, visible: bool) -> Route {
    if !popup
        && web_url(url)
        && url
            .split_once(':')
            .is_some_and(|(s, _)| s.eq_ignore_ascii_case("https"))
    {
        return Route::Page;
    }
    if !clicked || !visible {
        return Route::Denied;
    }
    if popup && trusted_sign_in(url) {
        Route::Popup
    } else if external(url) {
        Route::Outside
    } else {
        Route::Denied
    }
}

pub(super) fn attach(
    browser: &ICoreWebView2,
    submit: &Feedback,
    session: &Session,
    visible: Rc<Cell<bool>>,
) -> windows::core::Result<()> {
    let mut token = 0;
    let active = Rc::new(Cell::new(None));
    let started = active.clone();
    let shown = visible.clone();
    let (out, owner) = (submit.clone(), session.clone());
    // SAFETY: WebView2 invokes each handler on the creating STA. Free the
    // returned strings immediately. Leave all navigation and external link
    // handling to the controller after the callback has returned.
    unsafe {
        browser.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut address = PWSTR::null();
                args.Uri(&mut address)?;
                let url = take_pwstr(address);
                let mut click = BOOL(0);
                let mut redirected = BOOL(0);
                args.IsUserInitiated(&mut click)?;
                args.IsRedirected(&mut redirected)?;
                let route = destination(
                    &url,
                    false,
                    click.as_bool() && !redirected.as_bool(),
                    shown.get(),
                );
                args.SetCancel(route != Route::Page)?;
                let mut navigation = 0;
                args.NavigationId(&mut navigation)?;
                if route == Route::Page {
                    started.set(Some(navigation));
                } else if route == Route::Outside {
                    let _ = out.send(Command::External(owner.clone(), url));
                }
                Ok(())
            })),
            &mut token,
        )?;
        let (out, owner) = (submit.clone(), session.clone());
        // Wry denies popups by default. Its high-level callback does not
        // carry IsUserInitiated. Only reverse the default on the user's
        // Google sign-in click, where the opener receives the result.
        browser.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                args.SetHandled(true)?;
                let mut click = BOOL(0);
                args.IsUserInitiated(&mut click)?;
                if !click.as_bool() || !visible.get() {
                    return Ok(());
                }
                let mut address = PWSTR::null();
                args.Uri(&mut address)?;
                let url = take_pwstr(address);
                match destination(&url, true, true, true) {
                    Route::Popup => args.SetHandled(false)?,
                    Route::Outside => {
                        let _ = out.send(Command::External(owner.clone(), url));
                    }
                    _ => {}
                }
                Ok(())
            })),
            &mut token,
        )?;
        let (out, owner) = (submit.clone(), session.clone());
        browser.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut navigation = 0;
                args.NavigationId(&mut navigation)?;
                if active.get() != Some(navigation) {
                    return Ok(());
                }
                active.set(None);
                let mut success = BOOL(0);
                args.IsSuccess(&mut success)?;
                let mut status = 0;
                if let Ok(response) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                    response.HttpStatusCode(&mut status)?;
                }
                // An unavailable document gets the same retry UI as a lost
                // renderer. Retain the provider's own authentication pages.
                let _ = out.send(if success.as_bool() && status != 404 && status < 500 {
                    Command::Loaded(owner.clone())
                } else {
                    Command::Failed(owner.clone(), "Could not load this Claude artifact.".into())
                });
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_activated_links_can_leave_the_page() {
        for address in [
            "https://claude.ai/code/artifact/x",
            "HTTPS://ACCOUNTS.GOOGLE.COM/login",
            "https://provider.example/page",
        ] {
            assert_eq!(destination(address, false, false, false), Route::Page);
            assert_eq!(destination(address, true, false, true), Route::Denied);
            assert_eq!(destination(address, true, true, false), Route::Denied);
        }
        assert_eq!(
            destination("https://accounts.google.com/gsi/select", true, true, true),
            Route::Popup
        );
        assert_eq!(
            destination("https://example.org/link", true, true, true),
            Route::Outside
        );
        for address in [
            "HTTP://example.org/page",
            "tel:+15550000000",
            "mailto:a@example.org?subject=Task",
        ] {
            for popup in [false, true] {
                assert_eq!(destination(address, popup, true, true), Route::Outside);
                assert_eq!(destination(address, popup, true, false), Route::Denied);
                assert_eq!(destination(address, popup, false, true), Route::Denied);
            }
        }
        for address in [
            "mailto:",
            "tel://support",
            "mailto:hello%0D%0aBcc:somebody",
            "mailto:a\nb",
            "file:///tmp",
            "javascript:alert(1)",
            "edge://settings",
            "data:text/html,hi",
            "about:blank",
            "https://name:pass@accounts.google.com/login",
            "ms-settings:privacy",
        ] {
            for popup in [true, false] {
                assert_eq!(
                    destination(address, popup, true, true),
                    Route::Denied,
                    "{address}"
                );
            }
        }
    }
}
