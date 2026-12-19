//! Composer-local Mode and Model lists. Each list belongs to one active chat,
//! computer and provider. A late catalog may refresh labels and choices while
//! open, but never selects a different model just because an id disappeared.
use super::*;
use crate::appearance::has_model_print;
use crate::controls::Opened;

pub(super) struct Menus {
    owner: String,
    account: String,
    provider: Provider,
    mode: Entity<Picker>,
    model: Entity<Picker>,
    catalog: Vec<Choice>,
}

fn fallback(id: &str) -> &str {
    if id.is_empty() { "CLI default" } else { id }
}
fn entries(catalog: &[Value]) -> impl Iterator<Item = (&str, &str)> {
    catalog.iter().filter_map(|row| {
        let id = row["id"].as_str()?;
        Some((
            id,
            row["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| fallback(id)),
        ))
    })
}
fn choices(catalog: &[Value], current: &str) -> Vec<Choice> {
    let mut rows: Vec<_> = entries(catalog)
        .map(|(id, name)| Choice::new(id.to_owned(), name.to_owned()))
        .collect();
    if !rows.iter().any(|c| c.id == current) {
        rows.push(Choice::new(
            current.to_owned(),
            fallback(current).to_owned(),
        ));
    }
    rows
}
// The window redraws on every keystroke. Compare borrowed names and ids
// before allocating option text or changing a virtualized list's viewport.
fn fresh(rows: &[Choice], catalog: &[Value], current: &str) -> bool {
    let mut old = rows.iter();
    let mut listed = false;
    for (id, name) in entries(catalog) {
        if old
            .next()
            .is_none_or(|row| row.id != id || row.name != name)
        {
            return false;
        }
        listed |= current == id;
    }
    if !listed
        && old
            .next()
            .is_none_or(|c| c.id != current || c.name != fallback(current))
    {
        return false;
    }
    old.next().is_none()
}
fn print_name(name: &str) -> &str {
    name.strip_prefix("CLI default")
        .and_then(|s| s.trim_start().strip_prefix('·'))
        .map_or(name, str::trim_start)
}
fn model_name(choice: Option<&Choice>) -> &str {
    choice.map_or("CLI default", |c| {
        c.mark.as_deref().unwrap_or_else(|| print_name(&c.name))
    })
}
fn face(icon: AnyElement, label_text: &str, open: bool, small: bool) -> AnyElement {
    if small {
        return icon;
    }
    let p = palette();
    row()
        .gap(zoom_px(6.))
        .min_w_0()
        .max_w(ui_px(202.))
        .child(icon)
        .child(
            label(label_text.to_owned(), 13., p.txt)
                .min_w_0()
                .truncate(),
        )
        .child(crate::icon(
            if open { "chevron-up" } else { "chevron-down" },
            12.,
            p.dim,
        ))
        .into_any_element()
}
pub(super) fn offer_model(ws: &Workspace, cx: &App) -> bool {
    ws.ready
        && !ws.worker(cx)
        && (cfg!(target_family = "wasm") || ws.selected().is_some() || ws.location().is_some())
}
impl Menus {
    fn valid(&self, ws: &Workspace) -> bool {
        self.owner == ws.active
            && self.account == ws.connection()
            && self.provider == ws.settings().provider
    }

    fn new(ws: &Workspace, w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let provider = ws.settings().provider;
        let mode = cx.new(|cx| {
            let mut picker = Picker::new("Mode", w, cx)
                .caption("Choose mode")
                .width(288.)
                .render_adaptive_trigger(|choice, open, small| {
                    let plan = choice.is_some_and(|c| c.id == "plan");
                    let p = palette();
                    face(
                        icon(
                            "book-open",
                            16.,
                            if plan && small {
                                p.accent_text
                            } else {
                                p.muted
                            },
                        )
                        .into_any_element(),
                        if plan { "Plan" } else { "Build" },
                        open,
                        small,
                    )
                });
            if let Some(probe) = ws.inspect.clone() {
                picker = picker.inspect_options(move |_, c| {
                    probe
                        .bounds(format!("mode-{}", c.id).into())
                        .into_any_element()
                });
            }
            picker.set_options(
                vec![Choice::new("build", "Build"), Choice::new("plan", "Plan")],
                "build",
                cx,
            );
            picker
        });
        cx.subscribe_in(&mode, w, |s, source, pick: &Picked, w, cx| {
            let ws = s.ws();
            if !ws
                .writing
                .menus
                .as_ref()
                .is_some_and(|m| &m.mode == source && m.valid(ws))
                || ws.active_run().is_some()
                || !ws.ready
                || !matches!(pick.id.as_ref(), "build" | "plan")
            {
                return;
            }
            let mut next = ws.settings().clone();
            let plan = pick.id == "plan";
            if plan != next.flag("planMode") {
                next.extra.insert("planMode".into(), json!(plan));
                s.update_settings(next, false, w, cx);
            }
        })
        .detach();
        let model = cx.new(|cx| {
            let mark_probe = ws.inspect.clone();
            let mut picker = Picker::new("Model", w, cx)
                .width(288.)
                .caption("Choose model")
                .fallback_to_first(false)
                .render_leading(move |choice| {
                    model_mark(
                        print_name(&choice.name),
                        provider.id(),
                        None,
                        MarkShape::Pill,
                    )
                    .into_any_element()
                })
                .render_adaptive_trigger(move |choice, open, small| {
                    let name = model_name(choice);
                    let mark = if has_model_print(name, provider.id()) {
                        model_mark(
                            name,
                            provider.id(),
                            None,
                            if small {
                                MarkShape::Badge
                            } else {
                                MarkShape::Chip
                            },
                        )
                        .when_some(mark_probe.as_ref(), |d, p| {
                            d.child(p.bounds("model-art".into()))
                        })
                        .into_any_element()
                    } else {
                        icon("cpu", 16., palette().muted).into_any_element()
                    };
                    face(mark, name, open, small)
                });
            if let Some(probe) = ws.inspect.clone() {
                // Never publish a provider model id in the synthetic test probe.
                picker = picker.inspect_options(move |index, _| {
                    probe
                        .bounds(format!("model-item-{index}").into())
                        .into_any_element()
                });
            }
            picker
        });
        cx.subscribe_in(&model, w, |s, source, _: &Opened, w, cx| {
            let ws = s.ws();
            if ws
                .writing
                .menus
                .as_ref()
                .is_some_and(|m| &m.model == source && m.valid(ws))
                && !ws.store.models.contains_key(ws.connection())
                && ws.authenticated(ws.connection())
            {
                s.account_info(ws.connection().to_owned(), w, cx);
            }
        })
        .detach();
        cx.subscribe_in(&model, w, |s, source, pick: &Picked, w, cx| {
            let ws = s.ws();
            if ws
                .writing
                .menus
                .as_ref()
                .is_some_and(|m| &m.model == source && m.valid(ws))
                && offer_model(ws, cx)
                && ws.settings().model != pick.id.as_ref()
                && ws
                    .model_list()
                    .iter()
                    .any(|m| m["id"].as_str() == Some(pick.id.as_ref()))
            {
                s.choose_model(&pick.id, w, cx);
            }
        })
        .detach();
        Self {
            owner: ws.active.clone(),
            account: ws.connection().to_owned(),
            provider,
            mode,
            model,
            catalog: vec![],
        }
    }
    fn sync(&mut self, ws: &Workspace, cx: &mut Context<Studio>) {
        let settings = ws.settings();
        let plan = settings.flag("planMode");
        let mode = if plan { "plan" } else { "build" };
        self.mode.update(cx, |p, cx| {
            p.set_disabled(!ws.ready || ws.active_run().is_some(), cx);
            if !p.selected().is_some_and(|c| c.id == mode) {
                p.set_selected(mode, cx);
            }
        });
        let block = !offer_model(ws, cx);
        let selected = settings.model.as_str();
        let catalog = ws.model_list();
        self.model.update(cx, |p, cx| {
            p.set_disabled(block, cx);
            if !fresh(&self.catalog, catalog, selected)
                || p.selected()
                    .is_none_or(|c| c.id != selected || c.mark.is_none())
            {
                self.catalog = choices(catalog, selected);
                // The selected chip drops "CLI default ·" and resolves older
                // ids like the reply headings. List rows retain their names.
                if let Some(row) = self.catalog.iter_mut().find(|c| c.id == selected) {
                    row.mark = Some(ws.model_label().into());
                }
                p.set_options(self.catalog.clone(), selected, cx);
            }
        });
        if ws.page != Page::Chats || ws.panel.is_some() {
            for menu in [&self.mode, &self.model] {
                if menu.read(cx).is_open() {
                    menu.update(cx, |p, cx| p.dismiss(cx));
                }
            }
        }
    }
    pub(super) fn open(&self, cx: &App) -> bool {
        self.mode.read(cx).is_open() || self.model.read(cx).is_open()
    }
}

impl Studio {
    pub(super) fn setup_choices(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut menus = self
            .ws_mut()
            .writing
            .menus
            .take()
            .filter(|m| m.valid(self.ws()))
            .unwrap_or_else(|| Menus::new(self.ws(), w, cx));
        menus.sync(self.ws(), cx);
        self.ws_mut().writing.menus = Some(menus);
    }
    pub(super) fn show_model(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if !offer_model(self.ws(), cx) {
            return Err("Model selection is unavailable.".into());
        }
        self.ws_mut().resting = false;
        self.setup_choices(w, cx);
        self.ws()
            .writing
            .menus
            .as_ref()
            .unwrap()
            .model
            .update(cx, |p, cx| p.show(w, cx));
        Ok(())
    }
    pub(super) fn compact_model_width(&self, w: &Window, cx: &App) -> Pixels {
        let menus = self.ws().writing.menus.as_ref().expect("Composer choices");
        let name = model_name(menus.model.read(cx).selected());
        crate::appearance::badge_width(name, menus.provider.id(), w)
    }
    pub(super) fn choice_button(
        &self,
        model: bool,
        target: Option<Size<Pixels>>,
        cx: &mut Context<Self>,
    ) -> Div {
        let ws = self.ws();
        let menus = ws.writing.menus.as_ref().expect("Composer choices");
        let (id, menu) = if model {
            ("model", &menus.model)
        } else {
            ("plan-mode", &menus.mode)
        };
        menu.update(cx, |p, cx| {
            p.set_compact_size(target, cx);
            if !model {
                p.set_accent(target.is_some() && ws.settings().flag("planMode"), cx);
            }
        });
        div()
            .relative()
            .min_w_0()
            .when(!model || target.is_some(), |d| d.flex_none())
            .when_some(ws.inspect.as_ref(), |d, probe| {
                d.child(probe.bounds(id.into()))
            })
            .child(menu.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::{choices, fresh, print_name};
    use serde_json::json;

    #[test]
    fn preserve_missing_choices_until_the_catalog_catches_up() {
        let models = [
            json!({"id":"","name":"CLI default · Sonnet 5.5"}),
            json!({"id":"opus","name":"Opus 5"}),
        ];
        let rows = choices(&models, "unlisted");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2].id, "unlisted");
        assert_eq!(print_name(&rows[0].name), "Sonnet 5.5");
        assert!(fresh(&rows, &models, "unlisted"));
        assert!(!fresh(&rows, &models, "opus"));
        assert!(!fresh(&rows, &models, "another"));
        assert!(!fresh(&rows, &models[..1], "unlisted"));
        assert!(!fresh(
            &rows,
            &[models[0].clone(), json!({"id":"opus","name":"Opus 5.5"})],
            "unlisted"
        ));
        let rows = choices(&models, "opus");
        assert_eq!(rows.len(), 2);
        assert!(fresh(&rows, &models, ""));
        assert!(!fresh(&rows, &models[..1], "opus"));
        assert!(!fresh(&rows, &models, "unlisted"));
        assert_eq!(choices(&[], "")[0].name, "CLI default");
        assert_eq!(choices(&models[1..], "")[1].id, "");
    }
}
