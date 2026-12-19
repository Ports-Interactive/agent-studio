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
        "model" => s.show_model(w, cx)?,
        "reasoning" => s.show_panel(Panel::Effort, w, cx),
        "context" => s.open_context(w, cx),
        "instructions" => s.show_panel(Panel::Configure, w, cx),
        "rewind" => s.open_rewind(w, cx),
        "undo" => s.open_undo_files(w, cx),
        "import" => s.open_import(w, cx),
        "usage" => s.show_panel(Panel::Usage, w, cx),
        "reservations" if s.has_reservations(cx) => s.open_reservations(w, cx),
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
            if Studio::drawer_layout(w) {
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

pub(super) struct RepositoryTools {
    pub compare: Option<AnyElement>,
    pub branch: Option<AnyElement>,
}
pub(super) fn repository_controls(
    ws: &Workspace,
    phone: bool,
    target: Option<Size<Pixels>>,
    cx: &mut Context<Studio>,
) -> RepositoryTools {
    if let Some(chat) = ws.selected() {
        return RepositoryTools {
            compare: None,
            branch: crate::repositories::Repositories::worktree_indicator(chat, phone),
        };
    }
    ws.repos.view.update(cx, |repo, cx| {
        repo.set_compact_size(target, cx);
        RepositoryTools {
            compare: repo.compare_button(cx),
            branch: repo.branch_button(cx),
        }
    })
}
pub(super) fn repository_rows(
    ws: &Workspace,
    cx: &mut Context<Studio>,
) -> impl Iterator<Item = AnyElement> + use<> {
    ws.repos.view.update(cx, |repo, cx| {
        [repo.runs_row(cx), repo.starting(cx)].into_iter().flatten()
    })
}
impl Workspace {
    pub(super) fn starting(&self) -> bool {
        self.selected().is_none() && self.repos.locked(&self.active)
    }
}
