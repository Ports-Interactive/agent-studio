//! How the dialog is drawn: which computer, the way to the folder that is open, a field to find by or
//! to paste a path in, what the folder holds, and what can be done.
use super::{
    super::{NAME, paths, recent_in},
    FolderDialog, Line, close,
};
use crate::{
    kit::{
        Child, El, Press, cancel, dialog, el, field, go, ib_of, icon, item, menu, sideways_by,
        switch, tabs,
    },
    model::HasModel,
    ui::scroll_list,
};
use gpui_kit::{
    AnyElement, App, Context, Focusable as _, InteractiveElement as _, IntoElement, Render,
    SharedString, Styled as _, Window, list, point, px,
};

impl FolderDialog {
    /// Opens the folder at `path` as something is pressed.
    fn opens(
        path: SharedString,
        cx: &Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) + Clone + 'static {
        let own = cx.weak_entity();
        move |window, cx| {
            let _ = own.update(cx, |own, cx| {
                if !own.busy() {
                    own.load(path.clone(), window, cx);
                }
            });
        }
    }

    /// Which computer's folders show, and whether those that are hidden do.
    fn scope(&self, cx: &mut Context<Self>) -> El {
        let fleet = &cx.model().workspace.read(cx).settings().fleet;
        let views = fleet.computer_views();
        let list = self.ask.environments.iter().map(|place| {
            // One is called what its computer is, unless that has several.
            let holds = |view: &&crate::model::settings::ComputerView| {
                view.environments.iter().any(|own| own.id == place.id)
            };
            let view = views
                .iter()
                .find(holds)
                .filter(|view| view.environments.len() == 1);
            let name = view.map_or(&place.name, |view| &view.name).clone();
            (place.id.clone(), name, None)
        });
        let list: Vec<_> = list.collect();
        let computers = (list.len() > 1).then(|| {
            let own = cx.weak_entity();
            tabs(
                "Computer",
                &self.environment,
                list,
                move |id, window, cx| {
                    let _ = own.update(cx, |own, cx| own.choose_environment(id, window, cx));
                },
            )
            .key("folders/computers")
        });
        let own = cx.weak_entity();
        let hidden = switch("Hidden", None, self.hidden, true, move |on, _, cx| {
            let _ = own.update(cx, |own, cx| own.show_hidden(on, cx));
        });
        el("div.f-top")
            .child(computers.unwrap_or_else(|| el("span")))
            .child(hidden.key("folders/hidden"))
    }

    /// The way to the folder, each on it to open, and the places one goes to most.
    fn way(&self, window: &mut Window, cx: &mut Context<Self>) -> El {
        let parent = self.parent();
        let up = ib_of("arrow-up", 15., "One up")
            .key("folders/parent")
            .class_if(parent.is_none(), "dim")
            .disabled(parent.is_none());
        let up = up.press_if(parent.map(|parent| {
            let opens = Self::opens(parent, cx);
            move |_: &Press, window: &mut Window, cx: &mut App| opens(window, cx)
        }));
        let segments = paths::segments(&self.path);
        let count = segments.len();
        let mut crumbs: Vec<El> = Vec::with_capacity(count * 2);
        for (at, segment) in segments.into_iter().enumerate() {
            let path = SharedString::from(segment.path);
            let opens = Self::opens(path.clone(), cx);
            crumbs.push(
                el("button")
                    .key(SharedString::from(format!("folders/crumb/{path}")))
                    .title(path)
                    .child(segment.name)
                    .press(move |_, window, cx| opens(window, cx)),
            );
            if at + 1 < count {
                crumbs.push(icon("chevron-right", 12.));
            }
        }
        let own = cx.weak_entity();
        let places = ib_of("hard-drive", 15., "Places")
            .key("folders/places")
            .press(move |press, window, cx| {
                let own = own.clone();
                let holds = move |_: &mut Window, cx: &mut App| {
                    let held = own.update(cx, |own, cx| own.places(cx));
                    held.unwrap_or_default()
                };
                menu("places", press)
                    .label("Places")
                    .ends()
                    .open(holds, window, cx);
            });
        let path = el("div.f-path").role("navigation").says("Folder").child(up);
        // Only the way itself scrolls, so that what stands at its ends stays.
        let (scroll, ends) = self.way.clone();
        let own = scroll.clone();
        let crumbs = el("div.f-way")
            .children(crumbs)
            .laid(move |seen, crumbs, _, _| {
                if let Some(last) = crumbs.last().filter(|_| ends.take()) {
                    let past = (seen.right() - last.right()).min(px(0.));
                    own.set_offset(point(past, px(0.)));
                }
            });
        path.child(sideways_by("folders/way", &scroll, crumbs, window, cx))
            .child(places)
    }

    /// The folders chosen last, and the computer's own places.
    fn places(&mut self, cx: &mut Context<Self>) -> Vec<Child> {
        let mut all: Vec<Child> = Vec::new();
        let entry = |name: SharedString, glyph: &str, path: SharedString| {
            let opens = Self::opens(path.clone(), cx);
            let own = item(name)
                .icon(glyph)
                .press(move |window, cx| opens(window, cx));
            if path.is_empty() {
                own
            } else {
                own.title(path)
            }
        };
        let recent = self
            .environment()
            .map(|place| recent_in(&self.recent, place));
        let recent = recent.unwrap_or_default();
        if !recent.is_empty() {
            all.push(el("h5").child("Recent").into());
            all.extend(
                recent
                    .into_iter()
                    .map(|(name, path)| entry(name, "folder", path).into()),
            );
        }
        all.push(el("h5").child("Places").into());
        all.push(entry("Home".into(), "house", SharedString::default()).into());
        let places = self.places.get(&self.environment).into_iter().flatten();
        for place in places.filter(|place| place.kind != "home") {
            let glyph = match place.kind.as_ref() {
                "folder" => "folder-open",
                _ => "hard-drive",
            };
            all.push(entry(place.name.clone(), glyph, place.path.clone()).into());
        }
        all
    }

    fn folder(&self, at: usize, place: usize, window: &Window, cx: &mut Context<Self>) -> El {
        let entries = self.listing.as_ref().map(|listing| &listing.entries);
        let Some(entry) = entries.and_then(|entries| entries.get(place)) else {
            return el("span");
        };
        let glyph = if entry.repository {
            "folder-git-2"
        } else {
            "folder"
        };
        let opens = Self::opens(entry.path.clone(), cx);
        // The keyboard goes along them as over one list.
        let on = at == self.at && self.list.is_focused(window);
        el("button.line")
            .key(SharedString::from(format!("folders/folder/{}", entry.path)))
            .role("option")
            .selected(on)
            .class_if(on, "on")
            .tab(false)
            .title(entry.path.clone())
            .says(entry.name.clone())
            .child(icon(glyph, 16.))
            .child(el("span.name").child(el("span").child(entry.name.clone())))
            .children(entry.repository.then(|| el("small").child("git")))
            .child(icon("chevron-right", 13.))
            // The system's own windows open one by two presses. The second would open what is in its place by then.
            .press(move |press, window, cx| {
                if press.event.click_count() < 2 {
                    opens(window, cx);
                }
            })
    }

    fn line(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let line = match self.lines.get(at) {
            Some(Line::Folder(place)) => self.folder(at, *place, window, cx),
            Some(Line::Jump(path)) => {
                let opens = Self::opens(path.clone(), cx);
                el("button.line")
                    .key("folders/jump")
                    .child(icon("folder-open", 16.))
                    .child(el("span.name").child(el("span").child(format!("Open {path}"))))
                    .child(icon("chevron-right", 13.))
                    .press(move |_, window, cx| opens(window, cx))
            }
            Some(Line::Says(words)) => el("p.none").key("folders/says").child(words.clone()),
            Some(Line::Loads) => el("p.none").key("folders/says").child("Looks…"),
            None => el("span"),
        };
        line.into_any_element()
    }

    fn entries(&self, cx: &mut Context<Self>) -> El {
        let has_folders = self.first(&self.lines).is_some();
        let rows = list(
            self.rows.clone(),
            cx.processor(move |this, at: usize, window, cx| this.line(at, window, cx)),
        );
        let rows = scroll_list("folders/entries", &self.rows, rows.size_full()).size_full();
        el("div.f-list")
            .key("folders/list")
            .role("listbox")
            .says("Folders")
            .track_focus(&self.list.clone().tab_stop(has_folders))
            .on_key_down(cx.listener(Self::list_key))
            .put(rows)
    }
}

impl Render for FolderDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let saving = self.saving.is_some();
        let status = self.listing.as_ref().map(|listing| {
            let holds = paths::described(&listing.entries);
            match listing.truncated {
                true => format!("{holds}, the first 1,000 shown"),
                false => holds,
            }
        });
        let error = self.error.clone();
        let error = error.map(|error| {
            el("p.error")
                .key("folders/error")
                .role("alert")
                .child(error)
        });
        let find = field(&self.filter, "Filter, or paste a path").key("folders/filter");
        let own = cx.weak_entity();
        let uses = go("Use this folder")
            .key("folders/use")
            .disabled(self.usable().is_none())
            .press(move |_, _, cx| {
                let _ = own.update(cx, |own, cx| own.accept(cx));
            });
        let body: Vec<El> = [self.scope(cx), self.way(window, cx)]
            .into_iter()
            .chain([find.capture_key_down(cx.listener(Self::filter_key))])
            .chain(error)
            .chain([self.entries(cx)])
            .collect();
        let whole = dialog(NAME, "Choose a folder")
            .opens(&self.opens)
            .busy(saving)
            .first(&self.filter.focus_handle(cx))
            .on_close(|_, cx| close(cx))
            .children(body)
            .foot(el("small").key("folders/status").children(status))
            .foot(el("span.gap"))
            .foot(cancel("Cancel", |_, cx| close(cx)).disabled(saving))
            .foot(uses)
            .draw(window, cx);
        whole.on_key_down(cx.listener(Self::key))
    }
}
