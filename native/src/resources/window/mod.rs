//! The details of the sidebar's meters (ResourcesDialog.svelte): the last ten minutes of each, Agent
//! Studio's part under the rest, who uses what, and the GPUs.
mod gpus;
mod lines;
mod table;
mod tiles;

use super::words::Column;
use crate::{
    look::HasLook,
    model::{HasModel, Resources, resources::Details},
    ui::{TextStyles, report, report_width, spoken},
};
use gpui_kit::{
    App, AppContext as _, Context, FocusHandle, IntoElement, ParentElement, Render, ScrollHandle,
    SharedString, Styled, Window,
};
use std::{collections::HashSet, rc::Rc};

/// What the window goes by among what lies over the app's.
const NAME: &str = "resources";

pub struct ResourcesWindow {
    /// What the owners are listed by.
    sort: Column,
    /// The owners whose programs show, and those that show all of them.
    expanded: HashSet<SharedString>,
    all: HashSet<SharedString>,
    close: FocusHandle,
    scroll: ScrollHandle,
}

/// Opens the window.
pub fn open(cx: &mut App) {
    let nav = cx.model().nav.clone();
    if nav.read(cx).is_open(NAME) {
        return;
    }
    let view = cx.new(ResourcesWindow::new);
    nav.update(cx, |nav, cx| nav.open(NAME, view, cx));
}

fn close(cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(NAME, cx));
}

impl ResourcesWindow {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let resources = cx.model().resources.clone();
        resources.update(cx, |resources, cx| resources.shows_details(cx));
        cx.on_release(move |_, cx| {
            resources.update(cx, |resources, _| resources.hides_details());
        })
        .detach();
        Self {
            sort: Column::default(),
            expanded: HashSet::new(),
            all: HashSet::new(),
            close: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        }
    }
}

impl Render for ResourcesWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let resources = cx.model().resources.clone();
        let usage = Resources::read(&resources, cx);
        let inside = report_width(&self.scroll, window, cx);
        let reading = || {
            spoken("reading", "Reading…")
                .leading(look.leading_normal)
                .text_color(look.text_muted)
                .child("Reading…")
        };
        let shell = report(NAME, "Resources", &self.close, &self.scroll)
            .gap(18.)
            .on_close(|_, cx| close(cx));
        let Some(usage) = usage else {
            return shell.child(reading());
        };
        let history = resources.read(cx).history().clone();
        let tiles = tiles::tiles(&usage, &history, inside, cx);
        let shell = shell.child(tiles);
        let Some(details) = &usage.details else {
            return shell.child(reading());
        };
        let details: Rc<Details> = Rc::new(details.clone());
        let table = self.table(&details, usage.gpu.is_some(), window, cx);
        shell
            .scrolls(table)
            .children(gpus::gpus(&details.adapters, inside, window, cx))
    }
}
