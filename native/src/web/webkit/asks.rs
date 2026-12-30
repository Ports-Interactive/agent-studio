//! What a page asks its user, in the system's own panels over the window it is in, which WebKit leaves to the app.
//! WebKit ends the app where it is never told what came of one.
use block2::{DynBlock, RcBlock};
use objc2::{MainThreadMarker, MainThreadOnly as _, rc::Retained, runtime::Bool};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSModalResponse, NSModalResponseOK, NSOpenPanel, NSTextField,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, NSURL, ns_string};
use objc2_web_kit::{WKOpenPanelParameters, WKWebView};

/// The panel of a question, whose second button takes it back.
fn panel(says: &NSString, main: MainThreadMarker) -> Retained<NSAlert> {
    let panel = NSAlert::new(main);
    panel.setMessageText(says);
    panel.addButtonWithTitle(ns_string!("OK"));
    panel
}

/// Shows it over the window of `web`, and hands on whether its first button was pressed.
fn show(panel: &NSAlert, web: &WKWebView, then: impl Fn(bool) + 'static) {
    let Some(window) = web.window() else {
        return then(false);
    };
    let then =
        RcBlock::new(move |answer: NSModalResponse| then(answer == NSAlertFirstButtonReturn));
    panel.beginSheetModalForWindow_completionHandler(&window, Some(&then));
}

pub fn tell(web: &WKWebView, says: &NSString, done: &DynBlock<dyn Fn()>) {
    let done = done.copy();
    show(&panel(says, web.mtm()), web, move |_| done.call(()));
}

pub fn whether(web: &WKWebView, asked: &NSString, done: &DynBlock<dyn Fn(Bool)>) {
    let panel = panel(asked, web.mtm());
    panel.addButtonWithTitle(ns_string!("Cancel"));
    let done = done.copy();
    show(&panel, web, move |yes| done.call((Bool::new(yes),)));
}

pub fn text(
    web: &WKWebView,
    asked: &NSString,
    text: Option<&NSString>,
    done: &DynBlock<dyn Fn(*mut NSString)>,
) {
    let main = web.mtm();
    let panel = panel(asked, main);
    panel.addButtonWithTitle(ns_string!("Cancel"));
    let size = NSRect::new(NSPoint::ZERO, NSSize::new(280., 24.));
    let field = NSTextField::initWithFrame(NSTextField::alloc(main), size);
    if let Some(text) = text {
        field.setStringValue(text);
    }
    panel.setAccessoryView(Some(&field));
    panel.window().setInitialFirstResponder(Some(&field));
    let done = done.copy();
    show(&panel, web, move |yes| {
        let written = yes.then(|| field.stringValue());
        let written = written.as_ref().map_or(std::ptr::null(), Retained::as_ptr);
        done.call((written.cast_mut(),));
    });
}

pub fn files(
    web: &WKWebView,
    wants: &WKOpenPanelParameters,
    done: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>,
) {
    let Some(window) = web.window() else {
        return done.call((std::ptr::null_mut(),));
    };
    let panel = NSOpenPanel::openPanel(web.mtm());
    panel.setCanChooseFiles(true);
    // SAFETY: reads what the page takes.
    unsafe {
        panel.setAllowsMultipleSelection(wants.allowsMultipleSelection());
        panel.setCanChooseDirectories(wants.allowsDirectories());
    }
    let (chosen, done) = (panel.clone(), done.copy());
    let then = RcBlock::new(move |answer: NSModalResponse| {
        let files = (answer == NSModalResponseOK).then(|| chosen.URLs());
        let files = files.as_ref().map_or(std::ptr::null(), Retained::as_ptr);
        done.call((files.cast_mut(),));
    });
    panel.beginSheetModalForWindow_completionHandler(&window, &then);
}
