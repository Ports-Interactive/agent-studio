//! A screen's page as it is drawn (`ScreenPage` of the design's page): its head, with its name, its jobs
//! and what can be done with it, what is wrong, and its own page in the rest of the room.
use super::{jobs, menus, page::ScreenPage};
use crate::{
    frame,
    kit::{self, El, el, ib_of, icon},
    model::HasModel,
    web::{WebPage, web_view},
};
use gpui_kit::{
    App, Context, Corners, Entity, IntoElement, Render, RenderOnce, SharedString, Window, px,
};

/// What the computer that keeps a screen says of one it no longer has.
const GONE: &str = "no longer on this computer";

/// A live page with the corners of the element it fills, which cuts it nowhere by itself.
#[derive(IntoElement)]
struct Fills {
    web: Entity<WebPage>,
    name: SharedString,
}

impl RenderOnce for Fills {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let round = kit::around().map(|around| around.computed().radii);
        let round = round.map(|radii| radii.map(|radius| px(radius.px().unwrap_or(0.))));
        let [top_left, top_right, bottom_right, bottom_left] = round.unwrap_or_default();
        web_view(&self.web).named(self.name).rounded(Corners {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        })
    }
}

/// Something the page has to say, by its `role`, and whether that is bad.
struct Says {
    text: SharedString,
    role: &'static str,
    bad: bool,
}

impl ScreenPage {
    /// What its page waits for, each named once.
    fn waits_for(&self) -> Option<String> {
        let mut names: Vec<&str> = Vec::new();
        for (_, name) in &self.waits {
            if !names.contains(&&**name) {
                names.push(name);
            }
        }
        (!names.is_empty()).then(|| format!("Calling {}", names.join(", ")))
    }

    fn head(&self, online: bool, window: &Window, cx: &mut Context<Self>) -> El {
        let listed = self.listed(cx).unwrap_or_default();
        let there = online && self.detail.is_some();
        // Where it runs and what it is for, as the pointer rests on its name.
        let folder = match listed.folder.is_empty() {
            true => listed.folder_name().to_owned(),
            false => listed.folder.to_string(),
        };
        let about = [
            self.computer(cx).to_string(),
            folder,
            listed.description.to_string(),
        ];
        let about: Vec<_> = about.into_iter().filter(|part| !part.is_empty()).collect();
        let name = self.title(cx);
        let title = el("div.title")
            .child(icon(listed.glyph(), 15.))
            .child(
                el("b.named")
                    .key("screen/title")
                    .role("heading")
                    .says(name.clone())
                    .title(about.join(", "))
                    .child(name),
            )
            .children(self.elsewhere(cx).map(|name| {
                let own = el("span").role("paragraph").says(name.clone());
                own.child(name)
            }));
        let waits = self.waits_for().map(|waits| {
            el("span.says")
                .key("screen/waits")
                .role("status")
                .says(waits.clone())
                .child(el("i.light.work"))
                .child(waits)
        });
        let own = cx.entity();
        let (count, running) = (self.kept_jobs(), self.running());
        let jobs = (count > 0).then(|| {
            let page = own.clone();
            el("button.soft.small")
                .key("screen/jobs")
                .says(match running {
                    0 => format!("Jobs {count}"),
                    running => format!("Jobs {count}, {running} running"),
                })
                .disabled(!there)
                .children((running > 0).then(|| el("i.light.work")))
                .child("Jobs")
                .child(el("small").child(count.to_string()))
                .press(move |press, window, cx| jobs::open(&page, press, window, cx))
        });
        let loads = own.clone();
        let again = ib_of("refresh-cw", 15., "Load again")
            .key("screen/reload")
            .disabled(!online || self.loading)
            .press(move |_, _, cx| loads.update(cx, |page, cx| page.load(true, cx)));
        let id = self.id.clone();
        let more = ib_of("ellipsis", 16., "More")
            .key("screen/more")
            .press(move |press, window, cx| menus::open_more(&id, press, window, cx));
        let acts = waits.into_iter().chain(jobs).chain([again, more]);
        frame::head_of(vec![title], acts.collect(), true, window, cx)
    }

    /// The name of its computer, where that is another than this one.
    fn elsewhere(&self, cx: &App) -> Option<SharedString> {
        let here = cx.model().workspace.read(cx).installation()?.id.clone();
        (here != self.environment).then(|| self.computer(cx))
    }

    /// What is wrong with it now.
    fn says(&self, online: bool, cx: &App) -> Vec<Says> {
        let offline = (!online).then(|| Says {
            text: format!("{} is offline.", self.computer(cx)).into(),
            role: "status",
            bad: false,
        });
        let error = self.error.as_ref().map(|error| {
            let gone = error.contains(GONE);
            Says {
                text: if gone {
                    "This screen is gone.".into()
                } else {
                    error.clone()
                },
                role: "alert",
                bad: !gone,
            }
        });
        offline.into_iter().chain(error).collect()
    }
}

impl Render for ScreenPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let online = self.is_online(cx);
        let title = self.title(cx);
        let head = self.head(online, window, cx);
        let mut says = self.says(online, cx);
        let view = el("div.view")
            .key("screen")
            .role("region")
            .says(title.clone())
            .child(head);
        let Some(web) = self.web.clone() else {
            if says.is_empty() {
                says.push(Says {
                    text: "Opening screen…".into(),
                    role: "status",
                    bad: false,
                });
            }
            let lines = says.into_iter().map(|own| {
                let class = if own.bad { "error" } else { "none" };
                el("p")
                    .class(class)
                    .role(own.role)
                    .says(own.text.clone())
                    .child(own.text)
            });
            return view.child(el("div.page").children(lines));
        };
        let told = says.into_iter().map(|own| {
            el("div.told")
                .class_if(own.bad, "bad")
                .role(own.role)
                .says(own.text.clone())
                .child(icon("circle-alert", 14.))
                .child(el("span").child(own.text))
        });
        let fills = Fills {
            web,
            name: format!("{title} screen").into(),
        };
        view.children(told).child(
            el("div.fills")
                .key("screen/page")
                .may_come_later("The computer's browser draws it, and says when it is there")
                .put(fills),
        )
    }
}
