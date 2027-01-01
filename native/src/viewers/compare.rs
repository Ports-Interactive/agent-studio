//! Files a reply compares side by side (src/lib/comparison.ts), in the chat and in the viewer: what
//! each pane shows, and which follow which. An image keeps a view of its own in either place; a model
//! has one page, and so one camera, for both.
use super::{
    card::Act,
    file::comparison_key,
    image::Pictured,
    model::{Model, Told as ModelTold},
    picture,
    shelf::{self, Kept},
    shown::{self, comparison_detail, comparison_name, pane_label, reported},
    sync::{PaneKind, PaneView, Sync},
    viewer,
    zoomable::{Place, Told, Zoomable},
};
use crate::{
    chat::{Of, recall},
    model::{FileKind, SentFiles},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, SharedString, Window,
};
use std::rc::Rc;

/// Where a comparison shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    Chat,
    Viewer,
}

impl Where {
    const ALL: [Self; 2] = [Self::Chat, Self::Viewer];
}

/// One file of a comparison.
pub enum Pane {
    /// An image, as each place shows it.
    Image {
        image: Pictured,
        views: [Entity<Zoomable>; 2],
    },
    Model(Entity<Model>),
}

/// What the window recalls by that the panes of `group` move each on its own.
fn apart(group: &SentFiles) -> SharedString {
    format!("{}/apart", comparison_key(group)).into()
}

/// Escape was pressed in the page of one of its models.
pub struct Escaped;

pub struct Comparison {
    of: Of,
    pub group: Rc<SentFiles>,
    pub panes: Vec<Pane>,
    syncs: [Sync; 2],
    /// Its reader looks closer at a picture, or from farther away, in each place.
    zoomed: [bool; 2],
    /// They all show as small as they get, in each place.
    smallest: [bool; 2],
    /// The viewer shows it, and its models' places in the chat stand empty.
    large: bool,
    /// The comparison in the chat has the keyboard, from a press on one of its panes or controls.
    pub focus: FocusHandle,
}

impl EventEmitter<Escaped> for Comparison {}

/// Whether the picture of `view` gets any smaller, which one that is not there yet does not.
fn gets_smaller(view: &Zoomable) -> bool {
    view.is_ready() && !view.is_smallest()
}

impl Comparison {
    pub fn new(of: &Of, group: Rc<SentFiles>, cx: &mut Context<Self>) -> Self {
        let panes = group.files.iter().enumerate();
        let panes = panes.map(|(at, file)| {
            let kept = Kept::new(of, &group, file, cx);
            if shown::kind(file) == FileKind::Model {
                let key = kept.key();
                let chat = kept.chat.clone();
                let model = shelf::held(&chat, &key, |cx| cx.new(|cx| Model::new(kept, cx)), cx);
                cx.subscribe(&model, move |this, _, told, cx| {
                    this.model_told(at, told, cx)
                })
                .detach();
                cx.observe(&model, |_, _, cx| cx.notify()).detach();
                return Pane::Model(model);
            }
            let image = Pictured::of(&kept);
            let label = format!("Image {}, {}", at + 1, pane_label(file));
            let views = [Place::Inline, Place::Expanded].map(|place| {
                let picture = picture::kept(&image.source, cx);
                let name = file.name.clone();
                let size = reported(file);
                cx.new(|cx| Zoomable::new(picture, name, label.clone(), size, place, cx))
            });
            for (place, view) in Where::ALL.into_iter().zip(&views) {
                cx.subscribe(view, move |this, _, told, cx| {
                    this.image_told(at, place, told, cx);
                })
                .detach();
            }
            Pane::Image { image, views }
        });
        let panes: Vec<Pane> = panes.collect();
        let has_no_model = !panes.iter().any(|pane| matches!(pane, Pane::Model(_)));
        // As its reader left it.
        let is_apart = recall::is_open(&of.chat_id, &apart(&group), cx);
        let sync = || Sync::of(!is_apart);
        Self {
            of: of.clone(),
            group,
            panes,
            syncs: [sync(), sync()],
            zoomed: [false; 2],
            // Photos are, as they fit: what only small pictures change is drawn again for those alone.
            smallest: [has_no_model; 2],
            large: false,
            focus: cx.focus_handle(),
        }
    }

    pub fn name(&self) -> SharedString {
        comparison_name(&self.group.files)
    }

    pub fn detail(&self) -> SharedString {
        comparison_detail(&self.group.files)
    }

    /// The models it holds.
    pub fn models(&self) -> impl Iterator<Item = &Entity<Model>> {
        self.panes.iter().filter_map(|pane| match pane {
            Pane::Model(model) => Some(model),
            Pane::Image { .. } => None,
        })
    }

    /// Synced means something only where two panes show the same kind of file.
    pub fn can_sync(&self) -> bool {
        let models = self.models().count();
        models > 1 || self.panes.len() - models > 1
    }

    pub fn is_synced(&self) -> bool {
        self.syncs[0].synced
    }

    pub fn is_large(&self) -> bool {
        self.large
    }

    /// The viewer shows it, or no longer does.
    pub fn show_large(&mut self, large: bool, cx: &mut Context<Self>) {
        self.large = large;
        for model in self.models() {
            model.update(cx, |model, cx| {
                model.large = large;
                cx.notify();
            });
        }
        cx.notify();
    }

    /// The images of the chat take the wheel while the reader works in the comparison.
    pub fn engage(&self, engaged: bool, cx: &mut Context<Self>) {
        for pane in &self.panes {
            match pane {
                Pane::Image { views, .. } => {
                    views[0].update(cx, |view, _| view.engaged = engaged);
                }
                Pane::Model(model) if !self.large => {
                    model.update(cx, |model, cx| model.engage(engaged, cx));
                }
                Pane::Model(_) => {}
            }
        }
    }

    /// Where its models show now.
    fn place(&self) -> Where {
        match self.large {
            true => Where::Viewer,
            false => Where::Chat,
        }
    }

    fn view(&self, pane: usize, place: Where, cx: &App) -> Option<PaneView> {
        match self.panes.get(pane)? {
            Pane::Image { views, .. } => {
                let view = views[place as usize].read(cx).current()?;
                Some(PaneView::Image(view))
            }
            Pane::Model(model) => {
                let model = model.read(cx);
                match model.turntable() {
                    Some(views) => Some(PaneView::Turn(views.turn())),
                    None => model.camera().map(PaneView::Model),
                }
            }
        }
    }

    /// What kind each pane shows, once it is drawn there.
    fn kinds(&self, place: Where, cx: &App) -> Vec<Option<PaneKind>> {
        let kind = |at: usize| match &self.panes[at] {
            Pane::Image { .. } => self.view(at, place, cx).map(|view| view.kind()),
            Pane::Model(model) => Some(match model.read(cx).turntable() {
                Some(_) => PaneKind::Turn,
                None => PaneKind::Model,
            }),
        };
        (0..self.panes.len()).map(kind).collect()
    }

    /// The panes of its kind beside `from` show what it does.
    fn follow(&self, from: usize, place: Where, view: PaneView, cx: &mut Context<Self>) {
        for (at, pane) in self.panes.iter().enumerate() {
            if at == from {
                continue;
            }
            match (pane, view) {
                (Pane::Image { views, .. }, PaneView::Image(shared)) => {
                    views[place as usize].update(cx, |pane, cx| pane.take(shared, cx));
                }
                (Pane::Model(model), PaneView::Model(camera)) => model.update(cx, |model, cx| {
                    if model.turntable().is_none() {
                        model.follow(camera, cx);
                    }
                }),
                (Pane::Model(model), PaneView::Turn(turn)) => {
                    model.update(cx, |model, cx| model.follow_turn(turn, cx));
                }
                _ => {}
            }
        }
    }

    fn moved(&mut self, pane: usize, place: Where, view: PaneView, cx: &mut Context<Self>) {
        if self.syncs[place as usize].moved(pane, view.kind()) {
            self.follow(pane, place, view, cx);
        }
        self.stands(place, cx);
    }

    /// Takes how large its pictures show, by which what can be done with them all is told.
    fn stands(&mut self, place: Where, cx: &mut Context<Self>) {
        let at = place as usize;
        let views = || {
            self.panes.iter().filter_map(|pane| match pane {
                Pane::Image { views, .. } => Some(views[at].read(cx)),
                Pane::Model(_) => None,
            })
        };
        let zoomed = views().any(|view| !view.is_fitted());
        let smallest = views().count() == self.panes.len() && !views().any(gets_smaller);
        if (self.zoomed[at], self.smallest[at]) != (zoomed, smallest) {
            (self.zoomed[at], self.smallest[at]) = (zoomed, smallest);
            cx.notify();
        }
    }

    fn image_told(&mut self, pane: usize, place: Where, told: &Told, cx: &mut Context<Self>) {
        match told {
            Told::Moved(shared) => self.moved(pane, place, PaneView::Image(*shared), cx),
            // One that is drawn after the reader moved the others joins them.
            Told::Drawn => {
                let lead = self.syncs[place as usize].shares(pane, PaneKind::Image);
                let view = lead.and_then(|lead| self.view(lead, place, cx));
                if let (Some(PaneView::Image(shared)), Pane::Image { views, .. }) =
                    (view, &self.panes[pane])
                {
                    views[place as usize].update(cx, |view, cx| view.take(shared, cx));
                }
                self.stands(place, cx);
            }
            Told::Laid => self.stands(place, cx),
            // A click on an image in the chat, or Enter, opens all of them large.
            Told::Opened => {
                let (of, key) = (self.of.clone(), comparison_key(&self.group));
                cx.defer(move |cx| viewer::open(&of, &key, cx));
            }
            Told::Swiped { .. } | Told::Beside => {}
        }
    }

    fn model_told(&mut self, pane: usize, told: &ModelTold, cx: &mut Context<Self>) {
        let place = self.place();
        match told {
            ModelTold::Moved(camera) => self.moved(pane, place, PaneView::Model(*camera), cx),
            // The pictures another computer drew are one turn for both places.
            ModelTold::Turned(turn) => {
                self.moved(pane, Where::Chat, PaneView::Turn(*turn), cx);
            }
            ModelTold::Escaped => cx.emit(Escaped),
        }
    }

    /// Has the panes of a kind move together, or each on its own, in both places.
    pub fn sync(&mut self, synced: bool, cx: &mut Context<Self>) {
        recall::leaves(&self.of.chat_id, &apart(&self.group), !synced, cx);
        for place in Where::ALL {
            for lead in self.syncs[place as usize].choose(synced) {
                if let Some(view) = self.view(lead, place, cx) {
                    self.follow(lead, place, view, cx);
                }
            }
        }
        cx.notify();
    }

    /// Shows the panes a `factor` larger.
    pub fn zoom(&mut self, place: Where, factor: f64, cx: &mut Context<Self>) {
        let can = |at: usize| match &self.panes[at] {
            Pane::Image { views, .. } => {
                factor >= 1. || gets_smaller(views[place as usize].read(cx))
            }
            Pane::Model(_) => true,
        };
        for at in self.syncs[place as usize].acting(&self.kinds(place, cx), can) {
            match &self.panes[at] {
                Pane::Image { views, .. } => {
                    views[place as usize].update(cx, |view, cx| view.zoom_by(factor, cx));
                }
                // A camera closer by a factor shows the model that much larger.
                Pane::Model(model) => {
                    model.update(cx, |model, cx| model.zoom(1. / factor, cx));
                }
            }
        }
    }

    /// Whether each of its pictures shows whole, so that there is nothing to reset. Of a model nobody here knows that.
    pub fn is_whole(&self, place: Where) -> bool {
        let has_model = self.panes.iter().any(|pane| matches!(pane, Pane::Model(_)));
        !has_model && !self.zoomed[place as usize]
    }

    /// Whether none of its pictures gets any smaller. How far a model's camera goes nobody here knows.
    pub fn is_smallest(&self, place: Where) -> bool {
        self.smallest[place as usize]
    }

    pub fn reset(&mut self, place: Where, cx: &mut Context<Self>) {
        let can = |at: usize| match &self.panes[at] {
            Pane::Image { views, .. } => !views[place as usize].read(cx).is_fitted(),
            Pane::Model(_) => true,
        };
        for at in self.syncs[place as usize].acting(&self.kinds(place, cx), can) {
            match &self.panes[at] {
                Pane::Image { views, .. } => {
                    views[place as usize].update(cx, |view, cx| view.fit(cx));
                }
                Pane::Model(model) => model.update(cx, |model, cx| model.reset(cx)),
            }
        }
    }

    /// Whether any of its models moves by itself, and whether one plays.
    pub fn plays(&self, cx: &App) -> Option<bool> {
        let animated: Vec<_> = self
            .models()
            .filter(|model| !model.read(cx).clips().is_empty())
            .collect();
        (!animated.is_empty()).then(|| animated.iter().any(|model| model.read(cx).playing()))
    }

    pub fn play(&mut self, playing: bool, cx: &mut Context<Self>) {
        for model in self.models() {
            if !model.read(cx).clips().is_empty() {
                model.update(cx, |model, cx| model.play(playing, cx));
            }
        }
        cx.notify();
    }
}

/// What a control of a comparison does.
pub fn acts(
    comparison: &Entity<Comparison>,
    act: impl Fn(&mut Comparison, &mut Context<Comparison>) + 'static,
) -> Act {
    let comparison = comparison.clone();
    Rc::new(move |_: &mut Window, cx: &mut App| {
        comparison.update(cx, |comparison, cx| act(comparison, cx));
    })
}
