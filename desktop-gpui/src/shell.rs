use super::*;
use gpui_kit::base::{Transition, transition};

impl Studio {
    pub fn grip(&self, which: u8, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id(("grip", which as usize))
            .w(px(if which == 1 { 4. } else { 6. }))
            .h_full()
            .flex_none()
            .cursor_col_resize()
            .hover(|d| d.bg(rgba(FAINT)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, _, _, cx| {
                    s.drag = which;
                    cx.notify();
                }),
            )
    }
    pub(super) fn phone_header(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let chat = self.chat();
        row()
            .h(px(48.))
            .flex_none()
            .px(px(9.))
            .gap(px(7.))
            .child(self.tool("menu", "panel-left", "Conversations", Act::Side, w, cx))
            .child(mark(18., self.accent))
            .child(
                title(
                    if self.workflow {
                        workflow::NAME.to_owned()
                    } else {
                        chat.title.clone()
                    },
                    13.,
                    TXT,
                )
                .min_w_0()
                .flex_1()
                .truncate(),
            )
            .when(!self.workflow && !chat.turns.is_empty(), |d| {
                d.child(self.tool("first", "arrow-up", "First message", Act::Start, w, cx))
            })
            .child(self.tool("new-mobile", "plus", "New conversation", Act::New, w, cx))
    }
    pub fn topbar(&self, hidden: bool, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut top = row()
            .h(px(44.))
            .w_full()
            .flex_none()
            .pl(px(10.))
            .gap(px(4.));
        if hidden {
            top = top.child(self.tool("open-side", "panel-left", "Show sidebar", Act::Side, w, cx));
        }
        top = top
            .child(
                row()
                    .window_control_area(WindowControlArea::Drag)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        title(
                            if self.workflow {
                                workflow::NAME.to_string()
                            } else {
                                self.chat().title.clone()
                            },
                            13.,
                            TXT,
                        )
                        .truncate(),
                    ),
            )
            .child(
                row()
                    .gap(px(6.))
                    .pr(px(12.))
                    .child(div().size(px(6.)).bg(rgb(self.accent)).rounded_full())
                    .child(label("Offline preview", 11., MUTED)),
            );
        if cfg!(target_family = "wasm") {
            return top;
        }
        for (id, area, glyph, op) in [
            ("min", WindowControlArea::Min, "minus", Act::Min),
            ("max", WindowControlArea::Max, "square", Act::Max),
            ("close", WindowControlArea::Close, "x", Act::Close),
        ] {
            top = top.child(
                center()
                    .id(id)
                    .h_full()
                    .w(px(42.))
                    .window_control_area(area)
                    .hover(move |d| {
                        d.bg(if op == Act::Close {
                            rgba((ALERT << 8) | 255)
                        } else {
                            rgba(FAINT)
                        })
                    })
                    .child(icon(glyph, if op == Act::Max { 13. } else { 16. }, SUB))
                    .on_click(
                        cx.listener(move |s, e: &ClickEvent, w, cx| s.act(op, e.position(), w, cx)),
                    ),
            );
        }
        top
    }
    pub fn visible_chats(&self, query: &str) -> Vec<(usize, &Chat)> {
        let mut visible: Vec<_> = self
            .chats
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                if query.is_empty() {
                    c.archived == self.history
                } else {
                    c.title.to_lowercase().contains(query)
                        || c.turns
                            .iter()
                            .any(|t| t.prompt.to_lowercase().contains(query))
                }
            })
            .collect();
        visible.sort_by_key(|(i, c)| {
            (
                !c.pinned,
                if *i >= 8 {
                    (false, usize::MAX - *i)
                } else {
                    (true, *i)
                },
            )
        });
        visible
    }
    pub fn sidebar(&self, width: f32, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let left = col()
            .w(px(width))
            .h_full()
            .flex_none()
            .px(px(10.))
            .bg(rgb(NAV));
        let brand = row()
            .h(px(54.))
            .flex_none()
            .child(
                row()
                    .flex_1()
                    .pl(px(7.))
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .child(mark(19., self.accent))
                    .child(title("agent", 15., TXT).ml(px(10.)))
                    .child(label("studio", 15., MUTED)),
            )
            .child(self.tool("side", "panel-left", "Collapse sidebar", Act::Side, w, cx));
        let tabs = row()
            .h(px(38.))
            .gap(px(4.))
            .flex_none()
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                self.hit("agents", Act::History(false), cx)
                    .h_full()
                    .flex_1()
                    .justify_center()
                    .border_b_2()
                    .rounded_none()
                    .border_color(rgb(if !self.workflow { self.accent } else { NAV }))
                    .child(title(
                        "Agent",
                        12.5,
                        if !self.workflow { TXT } else { MUTED },
                    )),
            )
            .child(
                self.hit("workflows", Act::Workflow, cx)
                    .h_full()
                    .flex_1()
                    .justify_center()
                    .border_b_2()
                    .rounded_none()
                    .border_color(rgb(if self.workflow { self.accent } else { NAV }))
                    .child(title(
                        "Workflow",
                        12.5,
                        if self.workflow { TXT } else { MUTED },
                    )),
            )
            .child(self.tool("add", "plus", "New conversation  Ctrl+N", Act::New, w, cx));
        let mut pane = left.child(brand).child(tabs);
        if self.workflow {
            pane = pane.child(self.flow_list(cx));
        } else {
            let query = self.search.read(cx).value().to_lowercase();
            let count = self.chats.iter().filter(|c| !c.archived).count();
            let search = row()
                .w_full()
                .h(px(32.))
                .flex_none()
                .mt(px(12.))
                .mb(px(10.))
                .gap(px(7.))
                .px(px(9.))
                .rounded(px(8.))
                .bg(rgb(SHEET))
                .border_1()
                .border_color(rgb(LINE))
                .child(icon("search", 14., DIM))
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&self.search)
                            .appearance(false)
                            .with_size(ControlSize::Size(px(14.)))
                            .aria_label("Search conversations"),
                    ),
                );
            let mut toggle = row()
                .h(px(32.))
                .flex_none()
                .bg(rgb(SHEET))
                .border_1()
                .border_color(rgb(LINE))
                .rounded(px(8.))
                .p(px(2.));
            for (h, t, n) in [
                (false, "Active", count),
                (true, "History", self.chats.len() - count),
            ] {
                let on = self.history == h;
                toggle = toggle.child(
                    self.hit(t, Act::History(h), cx)
                        .flex_1()
                        .justify_center()
                        .h_full()
                        .gap(px(6.))
                        .when(on, |b| b.bg(rgb(FILL)).border_1().border_color(rgb(STRONG)))
                        .child(title(t, 12., if on { TXT } else { MUTED }))
                        .child(label(n.to_string(), 11., MUTED)),
                );
            }
            let mut list = col()
                .id("chat-list")
                .track_scroll(&self.panes[0].handle)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .py(px(13.))
                .gap(px(2.));
            let visible = self.visible_chats(&query);
            if visible.is_empty() {
                list = list.child(
                    label(
                        if query.is_empty() {
                            "No conversations"
                        } else {
                            "No matches"
                        },
                        12.,
                        MUTED,
                    )
                    .pl(px(10.))
                    .mt(px(9.)),
                );
            }
            for pinned in [true, false] {
                let items: Vec<_> = visible
                    .iter()
                    .copied()
                    .filter(|(_, chat)| chat.pinned == pinned)
                    .collect();
                if items.is_empty() {
                    continue;
                }
                list = list.child(
                    row()
                        .h(px(25.))
                        .mt(px(if pinned { 0. } else { 9. }))
                        .pl(px(9.))
                        .gap(px(7.))
                        .flex_none()
                        .child(icon(if pinned { "pin" } else { "laptop" }, 13., DIM))
                        .child(label(
                            if pinned { "Pinned" } else { "Desktop" },
                            11.5,
                            MUTED,
                        )),
                );
                if !pinned {
                    list = list.child(
                        self.hit("repo-group", Act::Folder, cx)
                            .gap(px(8.))
                            .h(px(28.))
                            .flex_none()
                            .pl(px(13.))
                            .child(icon(
                                if self.folder_closed {
                                    "chevron-right"
                                } else {
                                    "chevron-down"
                                },
                                12.,
                                MUTED,
                            ))
                            .child(icon(
                                if self.folder_closed {
                                    "folder"
                                } else {
                                    "folder-open"
                                },
                                14.,
                                MUTED,
                            ))
                            .child(title("agent-studio", 12.5, SUB)),
                    );
                    if self.folder_closed {
                        continue;
                    }
                }
                for (i, c) in items {
                    let selected = i == self.selected;
                    let mut chip = self
                        .hit(("row", i), Act::Pick(i), cx)
                        .relative()
                        .gap(px(8.))
                        .flex_none()
                        .h(px(31.))
                        .ml(px(if pinned { 3. } else { 14. }))
                        .px(px(8.))
                        .when(selected, |d| {
                            d.bg(rgb(LAYER)).child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .h(px(17.))
                                    .w(px(3.))
                                    .rounded_full()
                                    .bg(rgb(self.accent)),
                            )
                        })
                        .child(face(c.model, false))
                        .child(
                            label(c.title.clone(), 12.5, if selected { TXT } else { SUB })
                                .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                                .truncate()
                                .flex_1()
                                .min_w_0(),
                        )
                        .tooltip({
                            let name = c.title.clone();
                            move |w, cx| Tooltip::new(name.clone()).build(w, cx)
                        });
                    if c.run.is_some() {
                        chip = chip.child(spinning(self.motion, self.accent));
                    } else if !c.draft.is_empty() && !selected {
                        chip = chip.child(icon("square-pen", 13., MUTED));
                    }
                    list = list.child(chip);
                }
            }
            pane = pane.child(search).child(toggle).child(list);
        }
        #[cfg(not(target_family = "wasm"))]
        let pane = pane.child(rule()).child(self.meters(w, cx));
        pane.child(
            row()
                .h(px(53.))
                .flex_none()
                .gap(px(5.))
                .child(self.tool(
                    "stats",
                    "gauge",
                    "Snapshot details",
                    Act::Popup(Popup::Usage),
                    w,
                    cx,
                ))
                .child(self.tool(
                    "analytics",
                    "chart-no-axes-column",
                    "Language breakdown",
                    Act::ShowPage(0),
                    w,
                    cx,
                ))
                .child(self.tool(
                    "connections",
                    "plug",
                    "Connections",
                    Act::Popup(Popup::About),
                    w,
                    cx,
                ))
                .child(self.tool(
                    "settings",
                    "settings",
                    "Appearance",
                    Act::Popup(Popup::Settings),
                    w,
                    cx,
                )),
        )
    }
    pub fn toolbar(&self, width: f32, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut bar = row().px(px(14.)).h(px(48.)).flex_none().gap(px(2.));
        for (id, name, glyph, which) in [
            (
                "computer",
                if cfg!(target_family = "wasm") {
                    "Browser"
                } else {
                    "Desktop"
                },
                "laptop",
                Popup::About,
            ),
            ("folder", "agent-studio", "folder", Popup::Folder),
            (
                "provider",
                ["Codex", "Claude", "Gemini"][self.chat().model],
                "bot",
                Popup::Model,
            ),
        ] {
            if width < 690. && id == "computer" {
                continue;
            }
            if width < 530. && id == "folder" {
                continue;
            }
            if id != "computer"
                && !(width < 690. && id == "folder")
                && !(width < 530. && id == "provider")
            {
                bar = bar.child(divider());
            }
            bar = bar.child(
                self.hit(id, Act::Popup(which), cx)
                    .px(px(7.))
                    .gap(px(7.))
                    .h(px(30.))
                    .child(icon(glyph, 15., MUTED))
                    .child(title(name, 12.5, SUB))
                    .child(icon("chevron-down", 13., DIM)),
            );
        }
        let chat = self.chat();
        let n = chat.turns.len();
        bar = bar.child(fill_space());
        if width > 595. {
            bar = bar.child(self.tool(
                "archive",
                if chat.archived {
                    "archive-restore"
                } else {
                    "archive"
                },
                if chat.archived {
                    "Restore"
                } else {
                    "Move to history"
                },
                Act::Archive,
                w,
                cx,
            ));
        }
        bar = bar.child(self.tool(
            "pin",
            if chat.pinned { "pin-off" } else { "pin" },
            if chat.pinned { "Unpin" } else { "Pin" },
            Act::Pin,
            w,
            cx,
        ));
        if width > 640. && n > 0 && chat.run.is_none() {
            bar = bar.child(self.tool(
                "fork",
                "git-fork",
                "Fork conversation",
                Act::Fork(n - 1),
                w,
                cx,
            ));
        }
        if width > 730. && n > 0 {
            bar = bar.child(self.tool(
                "first",
                "arrow-up",
                "First message  Ctrl+Home",
                Act::Start,
                w,
                cx,
            ));
        }
        bar.child(self.tool(
            "context",
            "book-open",
            "Snapshot details",
            Act::Popup(Popup::Usage),
            w,
            cx,
        ))
        .child(self.tool(
            "prefs",
            "sliders-horizontal",
            "Appearance",
            Act::Popup(Popup::Settings),
            w,
            cx,
        ))
    }
    pub fn picker(
        &self,
        id: &'static str,
        caption: &'static str,
        glyph: &'static str,
        pop: Popup,
        on: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.hit(id, Act::Popup(pop), cx)
            .h(px(31.))
            .flex_none()
            .px(px(8.))
            .gap(px(7.))
            .child(icon(glyph, 15., if on { self.accent } else { MUTED }))
            .child(title(caption, 12.5, if on { self.accent } else { SUB }))
            .child(icon("chevron-down", 12., DIM))
    }
    pub fn composer(&self, width: f32, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = self.chat();
        let running = c.run.is_some();
        let typed = !self.compose.read(cx).value().trim().is_empty();
        let stop = running && !typed;
        let focus = self.compose.focus_handle(cx).is_focused(w);
        let mut holder = col().w_full().max_w(px(820.)).flex_none();
        for (i, q) in c.queue.iter().enumerate() {
            holder = holder.child(
                self.hit(("queued", i), Act::Queue(i), cx)
                    .h(px(30.))
                    .px(px(10.))
                    .gap(px(9.))
                    .child(icon("clock", 13., MUTED))
                    .child(label(q.clone(), 12., SUB).truncate().flex_1())
                    .child(icon("undo-2", 13., MUTED)),
            );
        }
        let mut tools =
            row()
                .h(px(32.))
                .gap(px(2.))
                .w_full()
                .flex_none()
                .child(if Self::compact(w) {
                    self.tool(
                        "mode",
                        if c.plan { "list-checks" } else { "hammer" },
                        if c.plan { "Plan" } else { "Build" },
                        Act::Popup(Popup::Mode),
                        w,
                        cx,
                    )
                } else {
                    self.picker(
                        "mode",
                        if c.plan { "Plan" } else { "Build" },
                        if c.plan { "list-checks" } else { "book-open" },
                        Popup::Mode,
                        c.plan,
                        cx,
                    )
                });
        if width > 555. || Self::compact(w) && width >= 342. {
            tools = tools.child(self.tool(
                "attach",
                "paperclip",
                "Open transcript  Ctrl+O",
                Act::OpenFile,
                w,
                cx,
            ));
        }
        if width > 555. || Self::compact(w) && width >= 354. {
            tools = tools.child(self.tool("fast", "zap", "Fast playback", Act::Fast, w, cx));
        }
        tools = tools
            .child(self.tool(
                "templates",
                "file-text",
                "Templates",
                Act::Popup(Popup::Templates),
                w,
                cx,
            ))
            .child(fill_space())
            .child(if Self::compact(w) && width < 355. {
                self.hit("model", Act::Popup(Popup::Model), cx)
                    .h(px(32.))
                    .gap(px(4.))
                    .px(px(5.))
                    .child(face(c.model, false))
                    .child(icon("chevron-down", 12., MUTED))
            } else {
                self.picker("model", MODELS[c.model], "cpu", Popup::Model, false, cx)
            });
        let anchor = self.slider.anchor.clone();
        let caption = if c.effort == 5 {
            "∞"
        } else {
            reasoning::levels(c.model)[c.effort]
        };
        let compact = width < 510.;
        let control = if compact {
            self.hit("effort", Act::Popup(Popup::Effort), cx)
                .size(px(32.))
                .justify_center()
                .flex_col()
                .gap(px(2.))
                .child(icon("brain", 15., self.accent))
                .child(if c.effort == 5 {
                    center().child(icon("infinity", 10., self.accent))
                } else {
                    let count = reasoning::levels(c.model).len() - usize::from(c.model == 0);
                    row().gap(px(1.)).children((0..count).map(|ix| {
                        div().w(px(3.)).h(px(2.)).bg(rgb(if ix <= c.effort {
                            self.accent
                        } else {
                            STRONG
                        }))
                    }))
                })
                .tooltip(move |w, cx| Tooltip::new(caption).build(w, cx))
        } else {
            self.picker(
                "effort",
                caption,
                "brain",
                Popup::Effort,
                self.menu.as_ref().is_some_and(|m| m.which == Popup::Effort),
                cx,
            )
        };
        tools = tools.child(
            control.relative().child(
                canvas(move |b, _, _| anchor.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            ),
        );
        let amt = if typed { 1.0_f32 } else { 0. };
        let t = if self.motion {
            transition(
                "send-enable",
                amt,
                Transition::new(Duration::from_millis(120)),
                w,
                cx,
            )
        } else {
            amt
        };
        let send = center()
            .id("send")
            .size(px(32.))
            .flex_none()
            .ml(px(7.))
            .rounded(px(10.))
            .bg(tint(FILL, self.accent, t))
            .when(stop, |d| d.bg(rgb(LAYER)).border_1().border_color(rgb(DIM)))
            .when(stop || typed, |d| {
                d.cursor_pointer()
                    .hover(|d| d.opacity(0.87))
                    .active(|d| d.opacity(0.72))
            })
            .child(icon(
                if stop { "circle-stop" } else { "arrow-up" },
                19.,
                if stop {
                    TXT
                } else if typed {
                    DARK
                } else {
                    DIM
                },
            ))
            .tooltip(move |w, cx| {
                Tooltip::new(if stop {
                    "Stop"
                } else if running {
                    "Queue"
                } else {
                    "Send"
                })
                .build(w, cx)
            })
            .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                s.act(
                    if stop { Act::Stop } else { Act::Send },
                    e.position(),
                    w,
                    cx,
                )
            }));
        let input = Textarea::new(&self.compose)
            .appearance(false)
            .bordered(false)
            .aria_label("Message")
            .with_size(ControlSize::Size(px(16.)));
        let editor = col()
            .bg(rgb(SHEET))
            .border_1()
            .border_color(rgb(if focus { STRONG } else { LINE }))
            .rounded(px(16.))
            .p(px(10.))
            .shadow_md()
            .child(
                div()
                    .w_full()
                    .min_h(px(
                        if Self::compact(w) || f32::from(w.viewport_size().height) < 720. {
                            48.
                        } else {
                            77.
                        },
                    ))
                    .px(px(5.))
                    .pt(px(4.))
                    .child(input),
            )
            .child(tools.child(send));
        holder = holder.child(editor);
        if Self::compact(w) {
            return center()
                .w_full()
                .flex_none()
                .px(px(8.))
                .pb(px(8.))
                .pt(px(4.))
                .child(holder);
        }
        let lengths = [
            (
                "Conversation",
                format!(
                    "{} turn{}",
                    c.turns.len(),
                    if c.turns.len() == 1 { "" } else { "s" }
                ),
                (c.turns.len() as f32 / self.data.entries.len() as f32).min(1.),
            ),
            (
                "Rust",
                format!("{} files", self.data.group("Rust").count),
                self.data.group("Rust").count as f32 / self.data.entries.len() as f32,
            ),
            (
                "TypeScript",
                format!("{} files", self.data.group("TypeScript").count),
                self.data.group("TypeScript").count as f32 / self.data.entries.len() as f32,
            ),
        ];
        let mut stats = self
            .hit("metrics", Act::Popup(Popup::Usage), cx)
            .pt(px(11.))
            .pb(px(5.))
            .px(px(8.))
            .gap(px(21.));
        for (i, (t, value, share)) in lengths.into_iter().enumerate() {
            if width < 550. && i == 2 {
                continue;
            }
            stats = stats.child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .child(
                        row()
                            .justify_between()
                            .child(label(t, 11., MUTED))
                            .child(title(value, 11., SUB)),
                    )
                    .child(
                        div().h(px(4.)).w_full().bg(rgb(FILL)).rounded_full().child(
                            div()
                                .h_full()
                                .w(relative(share))
                                .min_w(px(3.))
                                .rounded_full()
                                .bg(rgb(if i == 0 { self.accent } else { GREEN })),
                        ),
                    ),
            );
        }
        center()
            .w_full()
            .flex_none()
            .px(px(if width > 660. { 25. } else { 12. }))
            .pb(px(13.))
            .pt(px(8.))
            .child(holder.child(stats))
    }

    pub(super) fn shade(&self, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .absolute()
            .inset_0()
            .id("shade")
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    s.act(Act::Dismiss, e.position, w, cx);
                    cx.stop_propagation();
                }),
            )
    }
    pub(super) fn popup(&self, m: &Menu, width: f32, height: f32, cx: &mut Context<Self>) -> Div {
        let items: &[&'static str] = match m.which {
            Popup::Mode => &["Build", "Plan"],
            Popup::Model => &MODELS,
            Popup::Templates => &QUERIES,
            _ => &[],
        };
        let modal = items.is_empty();
        let wide = if m.which == Popup::Resources {
            396.
        } else if modal {
            344.
        } else if m.which == Popup::Templates {
            263.
        } else {
            198.
        };
        let wide = f32::min(wide, (width - 20.).max(1.));
        let x = if modal {
            (width - wide) / 2.
        } else {
            (f32::from(m.pos.x) - wide / 2.).clamp(10., (width - wide - 10.).max(10.))
        };
        let y = if m.which == Popup::Resources {
            height / 2. - 161.
        } else if modal {
            height / 2.
                - match m.which {
                    Popup::Settings => 116.,
                    Popup::About => 101.,
                    _ => 159.,
                }
        } else if f32::from(m.pos.y) < height / 2. {
            90.
        } else {
            height - 108. - items.len() as f32 * 35.
        };
        let y = y.max(4.);
        let mut boxx = col()
            .id("popup")
            .w(px(wide))
            .max_h(px((height - y - 4.).max(1.)))
            .overflow_y_scroll()
            .p(px(if modal { 19. } else { 5. }))
            .gap(px(3.))
            .rounded(px(12.))
            .bg(rgb(OVERLAY))
            .border_1()
            .border_color(rgb(STRONG))
            .shadow_lg()
            .occlude();
        for (i, &v) in items.iter().enumerate() {
            let (action, active) = match m.which {
                Popup::Model => (Act::SetModel(i), self.chat().model == i),
                Popup::Mode => (Act::Plan(i == 1), self.chat().plan == (i == 1)),
                _ => (Act::Template(i), false),
            };
            let mut item = self
                .hit(("choice", i), action, cx)
                .w_full()
                .h(px(32.))
                .px(px(9.))
                .gap(px(8.))
                .when(m.focus == i, |b| b.bg(rgb(FILL)));
            if m.which == Popup::Model {
                item = item.child(face(i, false));
            }
            if m.which == Popup::Mode {
                item = item.child(icon(
                    if i == 0 { "book-open" } else { "list-checks" },
                    15.,
                    MUTED,
                ));
            }
            boxx = boxx.child(
                item.child(label(v, 12.5, if active { self.accent } else { TXT }))
                    .child(fill_space())
                    .when(active, |d| d.child(icon("check", 14., self.accent))),
            );
        }
        if modal {
            let heading = match m.which {
                Popup::Settings => "Appearance",
                Popup::Usage => "Snapshot",
                Popup::Resources => "Resources",
                Popup::Folder => "agent-studio",
                _ => "Connections",
            };
            boxx = boxx
                .child(
                    row()
                        .mb(px(12.))
                        .child(title(heading, 16., TXT))
                        .child(fill_space())
                        .child(
                            self.hit("done", Act::Dismiss, cx)
                                .p(px(5.))
                                .child(icon("x", 16., SUB)),
                        ),
                )
                .child(rule());
            match m.which {
                #[cfg(not(target_family = "wasm"))]
                Popup::Resources => {
                    boxx = boxx.child(self.resource_details());
                }
                Popup::Settings => {
                    let mut accents = row()
                        .h(px(49.))
                        .gap(px(8.))
                        .child(label("Accent", 13., SUB))
                        .child(fill_space());
                    for (i, &color) in ACCENTS.iter().enumerate() {
                        accents = accents.child(
                            self.hit(("accent", i), Act::Accent(i), cx)
                                .justify_center()
                                .size(px(23.))
                                .rounded_full()
                                .bg(rgb(color))
                                .hover(move |d| d.bg(rgb(color)).opacity(0.85))
                                .when(self.accent == color, |d| d.child(icon("check", 14., DARK))),
                        );
                    }
                    boxx = boxx
                        .child(accents)
                        .child(
                            row()
                                .h(px(47.))
                                .child(label("Chat text", 13., SUB))
                                .child(fill_space())
                                .child(
                                    self.hit("smaller", Act::Resize(-1), cx)
                                        .p(px(7.))
                                        .child(icon("minus", 14., MUTED)),
                                )
                                .child(
                                    self.hit("reset", Act::Resize(0), cx)
                                        .px(px(7.))
                                        .child(title(format!("{} px", self.chat_size), 13., TXT)),
                                )
                                .child(
                                    self.hit("larger", Act::Resize(1), cx)
                                        .p(px(7.))
                                        .child(icon("plus", 14., MUTED)),
                                ),
                        )
                        .child(
                            row()
                                .h(px(48.))
                                .child(label("Animations", 13., SUB))
                                .child(fill_space())
                                .child(
                                    self.hit("motion", Act::Motion, cx)
                                        .w(px(36.))
                                        .h(px(20.))
                                        .px(px(3.))
                                        .rounded_full()
                                        .bg(rgb(if self.motion { self.accent } else { STRONG }))
                                        .when(self.motion, |d| d.justify_end())
                                        .child(
                                            div()
                                                .size(px(14.))
                                                .rounded_full()
                                                .bg(rgb(if self.motion { DARK } else { SUB })),
                                        ),
                                ),
                        );
                }
                Popup::About => {
                    let device = row()
                        .h(px(54.))
                        .gap(px(10.))
                        .child(icon("laptop", 17., MUTED))
                        .child(title(
                            if cfg!(target_family = "wasm") {
                                "Browser"
                            } else {
                                "Desktop"
                            },
                            13.,
                            TXT,
                        ))
                        .child(fill_space())
                        .child(label("Offline preview", 12., self.accent));
                    let examples = self
                        .hit("examples", Act::Popup(Popup::Templates), cx)
                        .mt(px(13.))
                        .p(px(7.))
                        .gap(px(9.))
                        .child(icon("file-text", 15., self.accent))
                        .child(title("Try a local query", 13., self.accent));
                    boxx = boxx
                        .child(device)
                        .child(label("Provider accounts are disconnected.", 13., SUB))
                        .child(examples);
                }
                _ => {
                    for g in &self.data.groups {
                        boxx = boxx.child(
                            row()
                                .h(px(26.))
                                .child(label(g.name.clone(), 12., SUB))
                                .child(fill_space())
                                .child(label(format!("{} files", g.count), 12., MUTED))
                                .child(
                                    title(engine::bytes(g.bytes), 12., TXT)
                                        .w(px(86.))
                                        .text_right(),
                                ),
                        );
                    }
                    boxx = boxx.child(rule()).child(
                        self.hit("chart", Act::ShowPage(0), cx)
                            .mt(px(8.))
                            .gap(px(8.))
                            .p(px(7.))
                            .child(icon("chart-pie", 16., self.accent))
                            .child(title("Open language breakdown", 13., self.accent)),
                    );
                }
            }
        }
        div().absolute().inset_0().child(self.shade(cx)).child(
            div()
                .absolute()
                .left(px(x.max(10.)))
                .top(px(y.max(8.)))
                .w(px(wide))
                .child(appear(boxx, "reveal-picker", self.motion && !modal)),
        )
    }
}
