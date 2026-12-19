//! The same ChoicePicker primitive drives the three settings, with a shared
//! width allocation. Folder choices across the workspace are resolved only
//! on opening the list, never while typing, scrolling or streaming a reply.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Computer,
    Folder,
    Agent,
}
impl Field {
    fn name(self) -> &'static str {
        match self {
            Self::Computer => "Computer",
            Self::Folder => "Folder",
            Self::Agent => "Agent",
        }
    }
    fn item_id(self, index: usize, id: &str) -> String {
        match self {
            Self::Computer => format!("env-{id}"),
            Self::Folder => match id {
                "standalone" | "browse" => format!("project-{id}"),
                _ => format!("project-{index}"),
            },
            Self::Agent => format!("agent-{id}"),
        }
    }
}
type Marks = Rc<RefCell<HashMap<SharedString, &'static [u8]>>>;
type Columns = Rc<RefCell<Vec<studio_usage::LimitSlot>>>;
#[derive(Clone, Copy, Default, PartialEq)]
struct Face {
    width: f32,
    arrow: bool,
    text: bool,
    unavailable: bool,
}
impl Face {
    fn spacing(self) -> (f32, f32) {
        if px(self.width) < zoom_px(95.) {
            (3., 3.)
        } else {
            (5., 6.)
        }
    }

    fn label_fits(self, field: Field, label: f32) -> bool {
        let (padding, gap) = self.spacing();
        let mark = if field == Field::Agent { 20. } else { 16. };
        let arrow = if self.arrow { gap + 12. } else { 0. };
        self.text && px(self.width) >= zoom_px(mark + padding * 2. + gap + arrow) + px(label)
    }
}
fn placeholder(field: Field, unavailable: bool) -> &'static str {
    match field {
        Field::Agent if unavailable => "No agents",
        Field::Agent => "Select agent",
        _ => field.name(),
    }
}
fn face(field: Field, c: Option<&Choice>, open: bool, fit: Face, marks: &Marks) -> AnyElement {
    let p = palette();
    let glyph = match field {
        Field::Computer => icon("laptop", 16., p.muted).into_any_element(),
        Field::Folder => {
            if c.is_some_and(|c| c.id == "standalone") {
                icon("message-circle", 16., p.muted).into_any_element()
            } else {
                icons::draw(
                    c.and_then(|c| marks.borrow().get(&c.id).copied()),
                    16.,
                    p.muted,
                )
            }
        }
        Field::Agent => match c.filter(|c| c.mark.is_some()) {
            Some(c) => {
                provider_mark(c.icon.unwrap_or_default(), c.mark.as_deref(), 20.).into_any_element()
            }
            None => icon("bot", 16., p.muted).into_any_element(),
        },
    };
    if !fit.text {
        if !fit.arrow {
            return glyph;
        }
        return row()
            .gap(zoom_px(5.))
            .child(glyph)
            .child(icon(
                if open { "chevron-up" } else { "chevron-down" },
                12.,
                p.dim,
            ))
            .into_any_element();
    }
    let name = c
        .map(|c| c.name.clone())
        .unwrap_or_else(|| placeholder(field, fit.unavailable).into());
    let (padding, gap) = fit.spacing();
    row()
        .justify_center()
        .w(px(fit.width))
        .px(zoom_px(padding))
        .gap(zoom_px(gap))
        .min_w_0()
        .child(glyph)
        .child(label(name, 13., p.sub).min_w_0().truncate())
        .when(fit.arrow, |d| {
            d.child(icon(
                if open { "chevron-up" } else { "chevron-down" },
                12.,
                p.dim,
            ))
        })
        .into_any_element()
}
struct List {
    field: Field,
    current: RefCell<Vec<Choice>>,
    fit: Rc<Cell<Face>>,
    picker: Entity<Picker>,
}
impl List {
    fn apply(&self, choices: Vec<Choice>, selection: &str, cx: &mut Context<Studio>) {
        let mut known = self.current.borrow_mut();
        let selected = self.picker.read(cx).selected().map(|c| c.id.as_ref());
        if *known != choices {
            known.clone_from(&choices);
            self.picker
                .update(cx, |p, cx| p.set_options(choices, selection, cx));
        } else if selected
            != choices
                .iter()
                .find(|c| c.id == selection)
                .map(|c| c.id.as_ref())
        {
            self.picker
                .update(cx, |p, cx| p.set_selected(selection, cx));
        }
    }
    fn new(
        field: Field,
        ws: &Workspace,
        marks: Marks,
        columns: Columns,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) -> Self {
        let fit = Rc::new(Cell::new(Face::default()));
        let state = fit.clone();
        let glyphs = marks.clone();
        let inspect = ws.inspect.clone();
        let owner = cx.weak_entity();
        let picker = cx.new(|cx| {
            let mut picker = Picker::new(field.name(), w, cx)
                .fallback_to_first(false)
                .caption(format!("Choose {}", field.name().to_lowercase()))
                .width(if field == Field::Folder { 340. } else { 288. })
                .render_trigger(move |c, open| face(field, c, open, state.get(), &glyphs));
            if let Some(probe) = ws.inspect.clone() {
                picker = picker.inspect_options(move |index, c| {
                    probe
                        .bounds(field.item_id(index, &c.id).into())
                        .into_any_element()
                });
            }
            match field {
                Field::Computer => picker,
                Field::Folder => picker.render_leading(move |c| {
                    let p = palette();
                    match c.id.as_ref() {
                        "standalone" => icon("message-circle", 16., p.muted).into_any_element(),
                        "browse" => icon("folder-search", 16., p.muted).into_any_element(),
                        _ => icons::draw(marks.borrow().get(&c.id).copied(), 16., p.muted),
                    }
                }),
                Field::Agent => picker
                    .render_leading(|c| {
                        provider_mark(c.icon.unwrap_or_default(), c.mark.as_deref(), 28.)
                            .into_any_element()
                    })
                    .render_described_aside(1., move |c, stacked, active, cx| {
                        if c.attention || c.disabled {
                            return (div().into_any_element(), None);
                        }
                        let cols = columns.borrow();
                        let selected = (!stacked).then_some(cols.as_slice());
                        let Some((bars, description)) = owner
                            .upgrade()
                            .and_then(|owner| owner.read(cx).picker_quota(&c.id, selected))
                        else {
                            return (div().into_any_element(), None);
                        };
                        let group = div()
                            .min_w_0()
                            .w_full()
                            .when(stacked, |d| d.pl(zoom_px(36.)).pt(zoom_px(3.)))
                            .child(bars)
                            .when_some(inspect.as_ref().filter(|_| active), |d, probe| {
                                d.relative()
                                    .child(probe.bounds(format!("agent-highlight-{}", c.id).into()))
                            });
                        (group.into_any_element(), Some(description))
                    }),
            }
        });
        cx.subscribe_in(&picker, w, move |s, _, item: &Picked, w, cx| {
            if s.ws().page != Page::Chats || s.ws().panel.is_some() {
                return;
            }
            match field {
                Field::Computer => s.choose_computer(&item.id, w, cx),
                Field::Folder => s.pick_project(&item.id, w, cx),
                Field::Agent => s.pick_agent(&item.id, w, cx),
            }
            cx.notify();
        })
        .detach();
        cx.subscribe_in(&picker, w, move |s, source, _: &Opened, w, cx| {
            if let Some(menus) = &s.ws().writing.header.menus {
                for list in menus.all() {
                    if source != &list.picker && list.picker.read(cx).is_open() {
                        list.picker.update(cx, |p, cx| p.dismiss(cx));
                    }
                }
                if field == Field::Folder {
                    menus.fill_projects(s.ws(), true, cx);
                }
            }
            if field == Field::Agent {
                s.refresh_agents(w, cx);
            }
            cx.notify();
        })
        .detach();
        Self {
            field,
            picker,
            current: Default::default(),
            fit,
        }
    }
}
pub(super) struct Menus {
    machine: List,
    project: List,
    account: List,
    pub agent: Entity<Picker>,
    marks: Marks,
    columns: Columns,
}
impl Menus {
    pub fn new(ws: &Workspace, w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let marks = Marks::default();
        let columns = Columns::default();
        let mut list = |field| List::new(field, ws, marks.clone(), columns.clone(), w, cx);
        let machine = list(Field::Computer);
        let project = list(Field::Folder);
        let account = list(Field::Agent);
        let agent = account.picker.clone();
        Self {
            machine,
            project,
            account,
            agent,
            marks,
            columns,
        }
    }
    fn all(&self) -> [&List; 3] {
        [&self.machine, &self.project, &self.account]
    }
    pub fn open(&self, cx: &App) -> bool {
        self.all().into_iter().any(|l| l.picker.read(cx).is_open())
    }
    pub fn close(&self, cx: &mut App) {
        for l in self.all() {
            if l.picker.read(cx).is_open() {
                l.picker.update(cx, |p, cx| p.dismiss(cx));
            }
        }
    }
    fn fill_projects(&self, ws: &Workspace, full: bool, cx: &mut Context<Studio>) {
        let entries = ws.project_options(full);
        let mut marks = self.marks.borrow_mut();
        marks.clear();
        for entry in &entries {
            if let Some(loc) = entry.location.as_ref().filter(|l| !l.path.is_empty())
                && let Some(data) = ws.writing.header.icons.get(&ws.store.meta, loc)
            {
                marks.insert(entry.choice.id.clone(), data);
            }
        }
        drop(marks);
        self.project.apply(
            entries.into_iter().map(|e| e.choice).collect(),
            &ws.current_project(),
            cx,
        );
    }
    fn refresh(&self, app: &Studio, cx: &mut Context<Studio>) -> bool {
        let ws = app.ws();
        let (machines, offline) = ws.computer_options();
        let exists = machines
            .iter()
            .any(|m| !m.disabled && m.id == ws.computer_id());
        self.machine.apply(machines, ws.computer_id(), cx);
        self.machine.picker.update(cx, |p, cx| {
            p.set_disabled(!ws.location_enabled(), cx);
            p.set_tooltip(
                ws.selected().map(|_| "Fixed for this conversation".into()),
                cx,
            );
        });
        if !self.project.picker.read(cx).is_open() {
            self.fill_projects(ws, false, cx);
        }
        self.project.picker.update(cx, |p, cx| {
            p.set_disabled(!ws.location_enabled() || !exists, cx);
            p.set_tooltip(p.selected().and_then(|c| c.title.clone()), cx);
        });
        let choices = ws.agent_choices();
        let empty = choices.is_empty();
        if self.agent.read(cx).is_open() {
            let slots = app.agent_columns(
                choices
                    .iter()
                    .filter(|c| !c.disabled && !c.attention)
                    .map(|c| c.id.as_ref()),
            );
            let count = slots.len() as f32;
            *self.columns.borrow_mut() = slots;
            let area = (154. * count + 12. * (count - 1.)).max(0.);
            self.agent.update(cx, |p, cx| {
                p.set_aside_size(
                    size(area, 32.),
                    if count == 0. { 288. } else { area + 312. },
                    cx,
                )
            });
        }
        self.account.apply(choices, ws.connection(), cx);
        let enabled = ws.agent_enabled(cx);
        self.agent.update(cx, |p, cx| {
            p.set_disabled(!enabled, cx);
            p.set_tooltip(Some(ws.agent_tooltip().into()), cx);
            p.set_placeholder(placeholder(Field::Agent, empty), cx);
        });
        offline
    }
    pub fn buttons(
        &self,
        app: &Studio,
        room: f32,
        phone: bool,
        w: &Window,
        cx: &mut Context<Studio>,
    ) -> Div {
        let offline = self.refresh(app, cx);
        let p = palette();
        let width = room / f32::from(zoom_px(1.));
        // Keep the selected computer, its state and the folder legible
        // together. The action menu stays fixed beside the touch scroller.
        // A graph card wraps the worker's fixed settings so its full model
        // and reasoning remain readable without a composer.
        let graph = app.ws().workflow_mode();
        let worker = app.ws().worker(cx);
        let scroll = phone && offline && !graph;
        let gap = if graph {
            2.
        } else if scroll || width < 360. {
            3.
        } else {
            6.
        };
        // Three triggers and two one-pixel separators leave four gaps.
        // The optional badge adds a fifth gap. Reserve its actual text in
        // the selected face so the row never ellipsizes the state itself.
        let available = width - 4. * gap - 2. / zoom();
        let badge = offline
            .then(|| {
                let text =
                    crate::controls::text_width_at_weight("Offline", 10., FontWeight::SEMIBOLD, w);
                (text + 1.) / zoom() + 14.
            })
            .filter(|size| scroll || available >= size + gap + 3. * 31.);
        let left = (available - badge.map_or(0., |size| size + gap)).max(1.);
        let labels = self.all().map(|list| {
            let label = list.picker.read(cx).selected().map_or_else(
                || placeholder(list.field, list.current.borrow().is_empty()),
                |c| c.name.as_ref(),
            );
            toolbar::measure(label, 13., w)
        });
        // A phone trigger has a larger hit area and more breathing room.
        // Constrained rows still share the remaining space, longest names first.
        let extra = if phone { 70. } else { 60. };
        let desired =
            labels.map(|label| (label / zoom() + extra).min(f32::from(ui_px(237.)) / zoom()));
        let widths = if graph {
            std::array::from_fn(|index| {
                let cap = if phone {
                    150.
                } else if index == 2 {
                    280.
                } else {
                    220.
                };
                let separator = [0., 7., 13.][index];
                (labels[index] / zoom() + extra)
                    .min(f32::from(ui_px(cap)) / zoom())
                    .min((width - separator).max(1.))
            })
        } else if scroll {
            labels.map(|label| (label / zoom() + 66.).min(f32::from(ui_px(150.)) / zoom()))
        } else {
            fit(left, desired)
        };
        let mut row = row().min_w_0().max_w(px(room)).gap(zoom_px(gap));
        for (i, (list, width)) in self.all().into_iter().zip(widths).enumerate() {
            let size = size(
                zoom_px(width),
                if phone { zoom_px(44.) } else { control_px(32.) },
            );
            let next = Face {
                width: f32::from(size.width),
                arrow: width >= 79. || (42.0..66.0).contains(&width),
                text: width >= 66.,
                unavailable: list.current.borrow().is_empty(),
            };
            let changed = list.fit.replace(next) != next;
            list.picker.update(cx, |p, cx| {
                p.set_compact_size(Some(size), cx);
                if changed {
                    cx.notify();
                }
            });
            if i != 0 && !graph {
                row = row.child(
                    div()
                        .w(px(1.))
                        .h(control_px(18.))
                        .bg(rgb(p.line))
                        .flex_none(),
                );
            }
            let trigger = div()
                .relative()
                .w(size.width)
                .h(size.height)
                .flex_none()
                .when_some(app.ws().inspect.as_ref(), |d, p| {
                    d.child(p.bounds(format!("location-{i}").into()))
                        .when(next.label_fits(list.field, labels[i]), |d| {
                            d.child(p.bounds(format!("location-{i}-full").into()))
                        })
                })
                .child(list.picker.clone());
            if graph && i != 0 {
                let (margin, height) = if i == 2 { (6., 20.) } else { (3., 16.) };
                row = row.child(
                    crate::appearance::row()
                        .flex_none()
                        .child(
                            div()
                                .w(px(1.))
                                .mx(zoom_px(margin))
                                .h(control_px(height))
                                .bg(rgb(p.strong))
                                .flex_none(),
                        )
                        .child(trigger),
                );
            } else {
                row = row.child(trigger);
            }
            if i == 0
                && let Some(size) = badge
            {
                row = row.child(
                    label("Offline", 10., p.orange)
                        .relative()
                        .flex_none()
                        .w(zoom_px(size))
                        .text_center()
                        .whitespace_nowrap()
                        .font_weight(FontWeight::SEMIBOLD)
                        .rounded_full()
                        .line_height(ui_px(18.))
                        .px(zoom_px(7.))
                        .bg(rgba(token_rgba("warning-soft")))
                        .when_some(app.ws().inspect.as_ref(), |d, probe| {
                            d.child(probe.bounds("offline-badge".into()))
                        }),
                );
            }
        }
        if worker {
            for setting in app.worker_levels(phone, cx) {
                row = row.child(setting);
            }
        }
        if graph {
            return row.flex_wrap().gap_y(zoom_px(2.));
        }
        if !scroll {
            return row;
        }
        // Preserve the mask outside the moving child and leave the
        // picker popovers anchored to their own scrolled triggers.
        let mask = |right: bool| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(zoom_px(10.))
                .when(right, |d| d.right_0())
                .when(!right, |d| d.left_0())
                .bg(linear_gradient(
                    if right { 270. } else { 90. },
                    linear_color_stop(rgb(p.bg), 0.),
                    linear_color_stop(rgb(p.bg).alpha(0.), 1.),
                ))
        };
        div()
            .relative()
            // A second header gap precedes the fill-space element.
            .w(px((room - f32::from(zoom_px(8.))).max(1.)))
            .flex_none()
            .child(
                row.id("offline-locations")
                    .role(Role::Group)
                    .aria_label("Computer, folder and agent")
                    .w_full()
                    .overflow_x_scroll(),
            )
            .child(mask(false))
            .child(mask(true))
    }
}
fn fit(mut room: f32, desired: [f32; 3]) -> [f32; 3] {
    let mut widths = [0.; 3];
    let mut order = [0, 1, 2];
    order.sort_by(|&a, &b| desired[a].total_cmp(&desired[b]));
    for (i, index) in order.into_iter().enumerate() {
        let next = desired[index].min(room / (3 - i) as f32).floor().max(1.);
        widths[index] = next;
        room -= next;
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::{Field, fit, placeholder};
    #[test]
    fn a_missing_agent_names_the_empty_or_unselected_state() {
        assert_eq!(placeholder(Field::Agent, true), "No agents");
        assert_eq!(placeholder(Field::Agent, false), "Select agent");
        assert_eq!(placeholder(Field::Computer, true), "Computer");
    }
    #[test]
    fn text_fits_beside_a_long_project() {
        assert_eq!(fit(330., [82., 650., 102.]), [82., 146., 102.]);
        for available in 138..560 {
            let actual = fit(available as f32, [230., 180., 260.]);
            assert!(actual.iter().sum::<f32>() <= available as f32);
            assert!(actual.iter().all(|w| *w >= 46.));
        }
    }
}
