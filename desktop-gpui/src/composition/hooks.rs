//! Routes to the shared workspace controllers, separate from completion,
//! keyboard handling, local drafts and transport-independent parsing.
use super::*;

pub(super) fn catalog(
    app: &mut Studio,
    request: Value,
    w: &mut Window,
    cx: &mut Context<Studio>,
    done: impl FnOnce(&mut Studio, Reply, &mut Window, &mut Context<Studio>) + 'static,
) {
    app.catalog_context(request, w, cx, done);
}

pub(super) fn open(
    s: &mut Studio,
    name: &str,
    w: &mut Window,
    cx: &mut Context<Studio>,
) -> Result<(), String> {
    match name {
        "model" => s.show_panel(Panel::Models, w, cx),
        "reasoning" => s.show_panel(Panel::Effort, w, cx),
        "context" => s.open_context(w, cx),
        "instructions" => s.show_panel(Panel::Configure, w, cx),
        "usage" => s.show_panel(Panel::Usage, w, cx),
        "connections" => s.visit(Page::Connections, w, cx),
        "settings" => s.visit(Page::Settings, w, cx),
        "costs" => s.visit(Page::Cost, w, cx),
        "time" => {
            let chat = s
                .ws()
                .selected()
                .ok_or("Open a conversation to see its time report.")?
                .id
                .clone();
            s.show_times(&chat, None, w, cx);
        }
        "screens" => {
            if s.ws().workflow_mode() || s.ws().shelf_view().is_none() {
                return Err("Screens are unavailable in this view.".into());
            }
            s.open_shelf(w, cx);
            if Studio::compact(w) {
                s.drawer = true;
            } else {
                s.collapsed = false;
            }
            if let Some(view) = s.ws().shelf_view() {
                view.update(cx, |v, cx| v.focus(w, cx));
            }
        }
        _ => return Err(format!("/{name} is unavailable in this view.")),
    }
    Ok(())
}
