use super::{changelog, *};
use jiff::tz::TimeZone;
use studio_usage::{DateLabels, DateStyle};

const INITIAL: usize = 5;

#[derive(Default)]
pub(super) struct About {
    reading: bool,
    pages: Option<Result<&'static [changelog::Release], ()>>,
    dates: HashMap<&'static str, String>,
    all: bool,
    toggled: HashSet<&'static str>,
}
impl About {
    pub(super) fn report(&self) -> Value {
        let pages = self.pages.and_then(Result::ok).unwrap_or_default();
        json!({"loading":self.reading,"error":matches!(self.pages,Some(Err(_))),
            "releases":pages.len(),"all":self.all,"toggled":self.toggled.len(),
            "changes":pages.iter().flat_map(|r|&r.groups).map(|g|g.items.len()).sum::<usize>()})
    }
}

fn change(item: &str) -> Div {
    let p = palette();
    let mut text = String::new();
    let mut runs = Vec::new();
    for (piece, code) in changelog::spans(item) {
        text.push_str(piece);
        runs.push(TextRun {
            len: piece.len(),
            font: font(if code { code_font() } else { interface_font() }),
            color: rgb(if code { p.txt } else { p.sub }).into(),
            background_color: code.then(|| rgba(token_rgba("code-inline-bg")).into()),
            underline: None,
            strikethrough: None,
        });
    }
    row()
        .items_start()
        .w_full()
        .gap(zoom_px(8.))
        .child(label("•", 13., p.muted).flex_none())
        .child(
            div()
                .min_w_0()
                .flex_1()
                .text_size(ui_px(13.))
                .line_height(ui_px(20.))
                .child(StyledText::new(text).with_runs(runs)),
        )
}

impl Studio {
    pub(in crate::workspace) fn open_about(&mut self, cx: &mut Context<Self>) {
        let ws = self.ws_mut();
        let about = &mut ws.updates.about;
        about.all = false;
        about.toggled.clear();
        if about.reading || about.pages.is_some() {
            return;
        }
        about.reading = true;
        let instance = ws.instance.clone();
        cx.spawn(async move |weak, app| {
            let notes = app
                .background_executor()
                .spawn(async { changelog::bundled() })
                .await;
            let _ = weak.update(app, |s, cx| {
                let ws = s.ws_mut();
                if ws.instance != instance {
                    return;
                }
                let about = &mut ws.updates.about;
                about.reading = false;
                about.pages = Some(notes);
                if let Ok(notes) = notes {
                    let locale = DateLabels::default();
                    for note in notes {
                        let date = note
                            .date
                            .at(12, 0, 0, 0)
                            .to_zoned(TimeZone::UTC)
                            .map(|z| locale.zoned(&z, DateStyle::YearMonthDay))
                            .unwrap_or_else(|_| note.date.to_string());
                        about.dates.insert(note.version, date);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::workspace) fn about_card(&self, width: f32, cx: &Context<Self>) -> Div {
        let p = palette();
        let updates = &self.ws().updates;
        let about = &updates.about;
        let version = updates.version();
        let product = if cfg!(target_family = "wasm") {
            "Agent Studio Viewer"
        } else {
            "Agent Studio"
        };
        let mut card = self
            .setting("info", "About", width)
            .child(
                row().gap(zoom_px(8.)).child(mark(17., p.accent)).child(
                    label(format!("{product} {version}"), 13., p.txt)
                        .min_w_0()
                        .truncate(),
                ),
            )
            .child(title("Changelog", 13., p.sub));
        let notes = match about.pages {
            None => return card.child(label("Loading the changelog…", 13., p.muted)),
            Some(Err(())) => {
                return card.child(label("The changelog could not be loaded.", 13., p.alert));
            }
            Some(Ok(notes)) => notes,
        };
        let initial = notes
            .iter()
            .find(|n| n.version == version)
            .or_else(|| notes.first())
            .map(|n| n.version);
        let shown = if about.all {
            notes
        } else {
            &notes[..notes.len().min(INITIAL)]
        };
        let mut list = col()
            .w_full()
            .rounded(radius(10.))
            .border_1()
            .border_color(rgb(p.line))
            .overflow_hidden();
        for (index, note) in shown.iter().enumerate() {
            let id = note.version;
            let open = (initial == Some(id)) != about.toggled.contains(id);
            let date = about.dates.get(id).cloned().unwrap_or_default();
            let header = self
                .action(
                    format!("release-{id}"),
                    format!("Version {id}"),
                    cx,
                    move |s, _, _| {
                        let toggled = &mut s.ws_mut().updates.about.toggled;
                        if !toggled.remove(id) {
                            toggled.insert(id);
                        }
                    },
                )
                .w_full()
                .rounded_none()
                .min_h(control_px(33.))
                .px(zoom_px(10.))
                .py(zoom_px(6.))
                .gap(zoom_px(8.))
                .flex_wrap()
                .aria_expanded(open)
                .when(index > 0, |d| d.border_t_1().border_color(rgb(p.line)))
                .child(icon(
                    if open {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    13.,
                    p.muted,
                ))
                .child(
                    label(id, 13., p.txt)
                        .font_family(code_font())
                        .font_weight(FontWeight::MEDIUM),
                )
                .child(label(date, 12., p.muted))
                .when(id == version, |d| {
                    d.child(
                        label("Current", 11., p.accent_text)
                            .font_weight(FontWeight::SEMIBOLD)
                            .rounded_full()
                            .bg(rgba(token_rgba("accent-soft")))
                            .px(zoom_px(7.))
                            .line_height(ui_px(18.)),
                    )
                });
            list = list.child(header);
            if open {
                let mut body = col()
                    .w_full()
                    .pl(zoom_px(if width < 480. { 14. } else { 31. }))
                    .pr(zoom_px(14.))
                    .pb(zoom_px(12.))
                    .gap(zoom_px(4.));
                if !note.summary.is_empty() {
                    body = body.child(label(note.summary.clone(), 13., p.sub).w_full());
                }
                for group in &note.groups {
                    body = body.child(title(group.title, 12., p.sub).mt(zoom_px(6.)));
                    for line in &group.items {
                        body = body.child(change(line));
                    }
                }
                list = list.child(body);
            }
        }
        card = card.child(list);
        if notes.len() > INITIAL {
            let text = if about.all {
                "Show fewer releases".into()
            } else {
                format!("Show all {} releases", notes.len())
            };
            card = card.child(
                row().child(
                    self.action("show-releases", text.clone(), cx, |s, _, _| {
                        let about = &mut s.ws_mut().updates.about;
                        about.all = !about.all;
                    })
                    .aria_expanded(about.all)
                    .min_h(control_px(30.))
                    .px(zoom_px(10.))
                    .border_1()
                    .border_color(rgba(token_rgba("border-strong")))
                    .bg(rgb(p.layer))
                    .child(label(text, 12., p.sub)),
                ),
            );
        }
        card
    }
}
