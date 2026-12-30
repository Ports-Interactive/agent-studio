use crate::element_scale::ElementScale;
use crate::window::a11y::ViewNodes;
use crate::{
    AnyElement, AnyEntity, AnyWeakEntity, App, AvailableSpace, Bounds, ContentMask, Context,
    Element, ElementId, Entity, EntityId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, PaintIndex, ParentElement, Pixels, Point, PrepaintStateIndex, Render, RenderOnce,
    ScaledPixels, Slide, Style, StyleRefinement, Styled, TakenOver, TextStyle, WeakEntity, div,
    size,
};
use crate::{Empty, Window};
use anyhow::Result;
use gpui_scheduler::Instant;
use gpui_util::collections::FxHashSet;
use refineable::Refineable;
use smallvec::SmallVec;
use std::mem;
use std::{
    any::{TypeId, type_name},
    fmt,
    ops::Range,
};

/// A dynamically-typed view handle that can be downcast to a specific `Entity<V>`.
///
/// This is the type-erased counterpart to [`ViewElement`]: it holds an entity plus
/// a function pointer to its render, and is itself a [`View`], so embedding it as an
/// element goes through the same [`ViewElement`] machinery as any other view.
#[derive(Clone, Debug)]
pub struct AnyView {
    entity: AnyEntity,
    render: fn(&AnyView, &mut Window, &mut App) -> AnyElement,
    view_type_name: &'static str,
}

impl<V: Render> From<Entity<V>> for AnyView {
    fn from(value: Entity<V>) -> Self {
        AnyView {
            entity: value.into_any(),
            render: any_view::render::<V>,
            view_type_name: type_name::<V>(),
        }
    }
}

impl AnyView {
    /// Embed this view as a cached [`ViewElement`] laid out at `style`.
    ///
    /// The rendered subtree is recycled from the previous frame unless
    /// [Context::notify] was called since it was rendered on the backing entity or on any
    /// other that was read to render it (or [Window::refresh] is called, which ignores
    /// caching).
    pub fn cached(self, style: StyleRefinement) -> ViewElement<AnyView> {
        self.into_element().cached(style)
    }

    /// As [`Entity::kept`].
    pub fn kept(self, width: Pixels, of: u64) -> ViewElement<AnyView> {
        self.into_element().kept(width, of)
    }

    /// As [`Entity::cached_while`].
    pub fn cached_while(self, style: StyleRefinement, of: u64) -> ViewElement<AnyView> {
        let mut element = self.into_element();
        element.keeps = Some(Keeps::Styled(style, Some(of)));
        element
    }

    /// Convert this to a weak handle.
    pub fn downgrade(&self) -> AnyWeakView {
        AnyWeakView {
            entity: self.entity.downgrade(),
            render: self.render,
            view_type_name: self.view_type_name,
        }
    }

    /// Convert this to a [Entity] of a specific type.
    /// If this handle does not contain a view of the specified type, returns itself in an `Err` variant.
    pub fn downcast<T: 'static>(self) -> Result<Entity<T>, Self> {
        match self.entity.downcast() {
            Ok(entity) => Ok(entity),
            Err(entity) => Err(Self {
                entity,
                render: self.render,
                view_type_name: self.view_type_name,
            }),
        }
    }

    /// Gets the [TypeId] of the underlying view.
    pub fn entity_type(&self) -> TypeId {
        self.entity.entity_type
    }

    /// The [`EntityId`] of this view.
    pub fn entity_id(&self) -> EntityId {
        self.entity.entity_id()
    }
}

impl PartialEq for AnyView {
    fn eq(&self, other: &Self) -> bool {
        self.entity == other.entity
    }
}

impl Eq for AnyView {}

/// `AnyView` is the type-erased [`View`]: its `render` is a function pointer rather
/// than a concrete type, but it participates in the reactive graph exactly like any
/// other view via [`ViewElement`].
impl View for AnyView {
    fn entity_id(&self) -> Option<EntityId> {
        Some(self.entity.entity_id())
    }

    #[cfg(not(gpui_hot_reload))]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.render)(&self, window, cx)
    }

    // The stored function pointer was captured from the original binary, so it must be looked up
    // in the jump table to reach the patched render.
    #[cfg(gpui_hot_reload)]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        subsecond::HotFn::current(self.render).call((&self, window, cx))
    }
}

impl<V: 'static + Render> IntoElement for Entity<V> {
    type Element = ViewElement<Entity<V>>;

    fn into_element(self) -> Self::Element {
        ViewElement::with_type_name(self, type_name::<V>())
    }

    #[inline(never)]
    fn into_any_element(self) -> AnyElement {
        self.into_element().into_any()
    }
}

impl IntoElement for AnyView {
    type Element = ViewElement<AnyView>;

    fn into_element(self) -> Self::Element {
        let view_type_name = self.view_type_name;
        ViewElement::with_type_name(self, view_type_name)
    }
}

/// A weak, dynamically-typed view handle.
pub struct AnyWeakView {
    entity: AnyWeakEntity,
    render: fn(&AnyView, &mut Window, &mut App) -> AnyElement,
    view_type_name: &'static str,
}

impl AnyWeakView {
    /// Upgrade to a strong `AnyView` handle, if the view is still alive.
    pub fn upgrade(&self) -> Option<AnyView> {
        let entity = self.entity.upgrade()?;
        Some(AnyView {
            entity,
            render: self.render,
            view_type_name: self.view_type_name,
        })
    }
}

impl<V: 'static + Render> From<WeakEntity<V>> for AnyWeakView {
    fn from(view: WeakEntity<V>) -> Self {
        AnyWeakView {
            entity: view.into(),
            render: any_view::render::<V>,
            view_type_name: type_name::<V>(),
        }
    }
}

impl PartialEq for AnyWeakView {
    fn eq(&self, other: &Self) -> bool {
        self.entity == other.entity
    }
}

impl std::fmt::Debug for AnyWeakView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnyWeakView")
            .field("entity_id", &self.entity.entity_id)
            .finish_non_exhaustive()
    }
}

mod any_view {
    use crate::{AnyElement, AnyView, App, IntoElement, Render, Window};

    pub(crate) fn render<V: 'static + Render>(
        view: &AnyView,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let view = view.clone().downcast::<V>().unwrap();
        // Record the view's Render type name so the accessibility debug dump can
        // attribute nodes to the view that produced them.
        #[cfg(debug_assertions)]
        window
            .a11y
            .view_type_names
            .insert(view.entity_id(), std::any::type_name::<V>());
        view.update(cx, |view, cx| view.render(window, cx).into_any_element())
    }
}

/// A renderable that participates in GPUI's reactive graph — the unifying model
/// behind [`Render`] and [`RenderOnce`].
///
/// When `entity_id()` returns `Some`, that id becomes the view's identity: it gets
/// a unique element-id space (so internal `use_state` / `.id(..)` never collide
/// across siblings) and `cx.notify()` on that entity re-renders only this view's
/// subtree. `None` behaves like a stateless component.
///
/// You rarely implement `View` directly. `Entity<T: Render>` and any `T: RenderOnce`
/// get a blanket impl below; implement it by hand only when a component needs both
/// parent-supplied props *and* a backing entity for identity.
pub trait View: 'static + Sized {
    /// This view's identity, if it has one. A view typically holds the backing
    /// entity as a field and returns its [`EntityId`] here.
    ///
    /// The id becomes this view's [`ElementId`], so two views keyed on the same
    /// entity must not be rendered at the same position in the element tree
    /// (e.g. as siblings under the same parent): their internal element state
    /// (`use_state`, scroll offsets, etc.) would silently collide. Nesting is
    /// fine — the id is scoped by the parent path.
    fn entity_id(&self) -> Option<EntityId>;

    /// Render this view into an element tree, consuming `self`.
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement;
}

/// A stateless component (`RenderOnce`) is a `View` with no identity.
impl<T: RenderOnce> View for T {
    fn entity_id(&self) -> Option<EntityId> {
        None
    }

    #[inline]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        RenderOnce::render(self, window, cx)
    }
}

/// An entity that renders itself (`Render`) is a `View` keyed on its own id.
impl<T: Render> View for Entity<T> {
    fn entity_id(&self) -> Option<EntityId> {
        Some(Entity::entity_id(self))
    }

    #[inline]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.update(cx, |this, cx| {
            Render::render(this, window, cx).into_any_element()
        })
    }
}

impl<T: Render> Entity<T> {
    /// Embed this entity as a cached [`ViewElement`] laid out at `style`.
    ///
    /// The rendered subtree is reused until the entity, or another one that was read to
    /// render it, is notified (or the cached bounds / text style change). Caching requires a definite size:
    /// a cached view is laid out from `style` and is *not* measured from its
    /// contents. Use [`ViewElement::new`] (or `.child(entity)`) for the
    /// uncached case.
    #[track_caller]
    pub fn cached(self, style: StyleRefinement) -> ViewElement<Entity<T>> {
        ViewElement::with_type_name(self, type_name::<T>()).cached(style)
    }

    /// Embed this entity as a cached [`ViewElement`] `width` wide and as high as its contents
    /// ask for, where [`Entity::cached`] has a height of its own.
    ///
    /// The rendered subtree is reused until the entity, or another one that was read to
    /// render it, is notified, and for as long as `of` stays the same: a number that changes
    /// with whatever else it is rendered from. Its contents are laid out apart from what is
    /// around them, in a column of their own.
    #[track_caller]
    pub fn kept(self, width: Pixels, of: u64) -> ViewElement<Entity<T>> {
        ViewElement::with_type_name(self, type_name::<T>()).kept(width, of)
    }

    /// As [`Entity::cached`], and only for as long as `of` stays the same, as with
    /// [`Entity::kept`].
    #[track_caller]
    pub fn cached_while(self, style: StyleRefinement, of: u64) -> ViewElement<Entity<T>> {
        let mut element = ViewElement::with_type_name(self, type_name::<T>());
        element.keeps = Some(Keeps::Styled(style, Some(of)));
        element
    }
}

/// The element type for [`View`] implementations. Wraps a `View` and hooks it
/// into layout, prepaint, and paint. Constructed via [`ViewElement::new`].
#[doc(hidden)]
pub struct ViewElement<V: View> {
    view: Option<V>,
    entity_id: Option<EntityId>,
    /// Its [`ElementId`], where that is not its entity's.
    name: Option<ElementId>,
    keeps: Option<Keeps>,
    /// The entities whose changes alone do not have it rendered again.
    but_for: SmallVec<[EntityId; 2]>,
    /// It stays as it was drawn, whatever it is rendered from.
    stands: bool,
    /// The same, since its number tells of all of that.
    stays: bool,
    /// It is moved as it was drawn where it comes to lie elsewhere, while it is no higher than this.
    slides: Option<Pixels>,
    /// It is drawn whole, to be seen as it was drawn at another size.
    stretches: bool,
    #[cfg(feature = "profiler")]
    view_type_name: &'static str,
    #[cfg(debug_assertions)]
    source: &'static core::panic::Location<'static>,
}

/// How a view whose rendered subtree is reused is laid out.
#[derive(Clone)]
enum Keeps {
    /// By a style, never by its contents, which are reused while the number stays the same.
    Styled(StyleRefinement, Option<u64>),
    /// This wide and as high as its contents, which are reused while the number stays the same.
    Measured(Pixels, u64),
}

impl<V: View> ViewElement<V> {
    /// Wrap a [`View`] as an element.
    #[track_caller]
    pub fn new(view: V) -> Self {
        Self::with_type_name(view, type_name::<V>())
    }

    /// Wraps a view whose draw time profiling attributes to `view_type_name`,
    /// such as an entity's type rather than [`Entity`]'s.
    #[track_caller]
    #[cfg_attr(not(feature = "profiler"), expect(unused_variables))]
    pub(crate) fn with_type_name(view: V, view_type_name: &'static str) -> Self {
        let entity_id = view.entity_id();
        ViewElement {
            entity_id,
            name: None,
            keeps: None,
            but_for: SmallVec::new(),
            stands: false,
            stays: false,
            slides: None,
            stretches: false,
            #[cfg(feature = "profiler")]
            view_type_name,
            view: Some(view),
            #[cfg(debug_assertions)]
            source: core::panic::Location::caller(),
        }
    }

    /// Enable caching of this view's rendered subtree, laid out at `style`.
    /// The composer supplies the layout style because caching skips rendering
    /// the contents to measure them.
    ///
    /// Crate-private on purpose: caching is only sound for entity-backed views,
    /// where [`Context::notify`] is the contract that busts the cache. A stateless
    /// view has no such contract, so a frozen subtree could never be invalidated.
    /// Reach this through [`Entity::cached`] or [`AnyView::cached`], which are
    /// entity-backed by construction.
    pub(crate) fn cached(mut self, style: StyleRefinement) -> Self {
        self.keeps = Some(Keeps::Styled(style, None));
        self
    }

    /// Gives the elements within it the same ids whichever entity it is rendered from, as one
    /// that is made again each time it comes into sight.
    pub fn named(mut self, name: impl Into<ElementId>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Keeps the rendered subtree as these `entities` change, which the number given to
    /// [`Entity::kept`] or [`Entity::cached_while`] tells of as far as they matter to this view:
    /// ones that change many times a second, of which most views show little.
    pub fn but_for(mut self, entities: impl IntoIterator<Item = EntityId>) -> Self {
        self.but_for = entities.into_iter().collect();
        self
    }

    /// Where `stands`, leaves a view of [`Entity::cached_while`] as it was drawn last, whatever
    /// changed since and even as [`Window::refresh`] has the rest drawn anew: what is to take its
    /// place is not ready to be seen. Give it another number once it does not stand any more, which
    /// has it rendered. It is before that too where it was not drawn in the frame before, or has
    /// another size by now.
    pub fn stands(mut self, stands: bool) -> Self {
        self.stands = stands;
        self
    }

    /// Where it `stays`, leaves a view of [`Entity::cached_while`] as it was drawn, as [`Self::stands`] does, for as
    /// long as its number is the same: that tells of everything it shows, so nothing is to take its place, and
    /// assistive technology is told of it as of any other. One that slides is not drawn anew where it came to rest
    /// either, so nothing in it may go by where it is, as what answers the pointer does.
    pub fn stays(mut self, stays: bool) -> Self {
        self.stays = stays;
        self
    }

    /// Moves a view of [`Entity::kept`] as it was drawn where nothing but its place changed, as in
    /// a page that scrolls, rather than render it at each. It is rendered whole for that, out of
    /// sight too: one that makes only what is in sight of it must not slide. What it noted of its
    /// place is out of date until it is rendered again, which is once it came to rest, and as a
    /// press comes.
    pub fn slides(self) -> Self {
        self.slides_up_to(Pixels::MAX)
    }

    /// As [`Self::slides`], where it comes out no higher than `most`: one much higher than what shows of it takes
    /// longer to render whole than what is in sight of it does each time.
    pub fn slides_up_to(mut self, most: Pixels) -> Self {
        self.slides = Some(most);
        self
    }

    /// Draws the view whole, out of sight too, so that it can be seen from elsewhere and at another size
    /// ([`Window::with_scale_between`]) as it was drawn, for as long as nothing else of it changes. Its letters are
    /// stretched then, as a browser has them while something is on its way: give it another number once it is to be
    /// read at that size.
    pub fn stretches(mut self) -> Self {
        self.stretches = true;
        self
    }

    /// As [`Self::cached`], `width` wide and as high as its contents ask for.
    pub(crate) fn kept(mut self, width: Pixels, of: u64) -> Self {
        self.keeps = Some(Keeps::Measured(width, of));
        self
    }
}

struct ViewElementState {
    entity: EntityId,
    /// What it was rendered from beside entities, where that was told.
    of: Option<u64>,
    /// The last frame it was rendered or reused in, by itself or with the view around it, and the
    /// last one it was painted in: what the ranges below are of.
    frame: u64,
    painted: u64,
    /// How wide it was asked to be, where it has the height its contents ask for, and that height:
    /// what its bounds make of it is off by a 64th of a pixel at some places in the window.
    width: Option<Pixels>,
    height: Pixels,
    /// What its contents used before its prepaint, as they were laid out to find its height.
    measured: Range<PrepaintStateIndex>,
    prepaint_range: Range<PrepaintStateIndex>,
    paint_range: Range<PaintIndex>,
    cache_key: ViewElementCacheKey,
    /// Within a view that slides, what clips that, as far as it shows: its own mask says nothing of
    /// it, since all of it is drawn.
    clip: Option<ContentMask<Pixels>>,
    /// The same as it was painted: less while something around both cuts them off as that paints.
    painted_clip: Option<ContentMask<Pixels>>,
    /// The entities the view accessed while it was last drawn, in any phase,
    /// restored when its prepaint is reused so the window stays subscribed.
    accessed_entities: FxHashSet<EntityId>,
    /// What it told assistive technology, told again when its prepaint is reused.
    a11y_nodes: Option<ViewNodes>,
    /// It stood while something it was rendered from changed: the views within it, which were not
    /// asked meanwhile, are out of date too.
    missed: bool,
    /// It was painted while something around it cut it off that says so as it paints alone, as what fades in shows
    /// nothing at first: what it painted then is not all of it.
    cut: bool,
    /// What news changed of what it is rendered from, for which it waits for its turn.
    waits: Option<Box<Waits>>,
    /// What it shows, by the number its rendering told (`Window::tell_shown`).
    shown: Option<u64>,
    /// It was drawn whole, to be moved so.
    whole: bool,
    /// What it was painted at the size of.
    scale: Option<ElementScale>,
    /// As far as what it painted shows, which is told of what is seen at another size as it paints alone.
    shown_in: Bounds<ScaledPixels>,
    /// It moved since it was drawn, or has more room than it had, or less, and how it did in this frame, for its paint.
    slid: bool,
    slide: Option<Slide>,
    /// It lies where it did and shows another part of itself, since the view around it, which slides, was drawn anew with
    /// more room, or less.
    recut: bool,
}

impl ViewElementState {
    /// Follows what was laid out and prepainted of it into the frame that took it over with the
    /// view around it: the range of that view before its prepaint, and that of its prepaint, with
    /// what they told assistive technology before and now. It can then be reused by itself in the
    /// next frame, as something else of that view changes.
    fn taken_over(
        &mut self,
        frame: u64,
        (measured, prepainted): (
            &TakenOver<PrepaintStateIndex>,
            &TakenOver<PrepaintStateIndex>,
        ),
        told: (Option<&(u64, Range<usize>)>, Option<&ViewNodes>),
        (slide, is_recut): (Option<&Slide>, bool),
    ) {
        if self.frame + 1 != frame {
            return;
        }
        if let Some(slide) = slide {
            // What clips it is of the view around it, and moves too. It has to be drawn anew as that has.
            self.slid |= !is_recut;
            self.recut |= is_recut;
            self.cache_key.bounds.origin += slide.by;
            self.cache_key.content_mask.bounds.origin += slide.by;
            self.clip = Some(slide.clip);
            if told.1.is_none()
                && let Some(nodes) = &mut self.a11y_nodes
            {
                nodes.moves(slide.by);
            }
        }
        let Some(prepaint_range) = prepainted.moves(&self.prepaint_range) else {
            return;
        };
        let own = prepainted.moves(&self.measured);
        let Some(measured) = own.or_else(|| measured.moves(&self.measured)) else {
            return;
        };
        (self.prepaint_range, self.measured) = (prepaint_range, measured);
        self.frame = frame;
        if let (Some(from), Some(to)) = told {
            let nodes = self.a11y_nodes.take();
            self.a11y_nodes = nodes.and_then(|nodes| nodes.told_with(from, to));
        }
    }

    /// Whether anything of it shows where it is now.
    fn is_in_sight(&self) -> bool {
        let key = &self.cache_key;
        let shows = key.bounds.intersect(&key.content_mask.bounds);
        let shows = self.clip.map_or(shows, |clip| shows.intersect(&clip.bounds));
        !shows.is_empty()
    }

    /// Whether what it drew is of the frame before this one, and still can be drawn from.
    fn can_stand(&self, window: &Window) -> bool {
        !window.is_tiles_stale
            && self.frame + 1 == window.frame_number
            && self.painted == self.frame
            && !self.cut
    }

    /// Whether nothing the view was rendered from has changed since, but for the entities it is told
    /// of otherwise.
    fn is_current(&self, entity_id: EntityId, but_for: &[EntityId], window: &Window) -> bool {
        let is_current = self.is_current_but(entity_id, window, |id| but_for.contains(id));
        is_current && self.waits.is_none() && self.is_told(window)
    }

    /// Whether assistive technology knows what it is, or nobody is to be told now.
    fn is_told(&self, window: &Window) -> bool {
        window.a11y.can_retell(self.a11y_nodes.as_ref())
    }

    /// Whether it shows what it should, but for news of what it was rendered from (`App::tell_as_news`): what has it out
    /// of date is that, or that nobody was told as it was drawn.
    fn is_late(
        &self,
        entity_id: EntityId,
        but_for: &[EntityId],
        window: &Window,
        cx: &App,
    ) -> bool {
        let is_news = |id: &EntityId| but_for.contains(id) || cx.news.contains(id);
        !self.missed && self.is_current_but(entity_id, window, is_news)
    }

    /// Whether nothing the view was rendered from has changed since, but for the entities `but` names.
    fn is_current_but(
        &self,
        entity_id: EntityId,
        window: &Window,
        but: impl Fn(&EntityId) -> bool,
    ) -> bool {
        let mut changed = window
            .changed_entities
            .intersection(&self.accessed_entities);
        self.cache_key.text_style == window.text_style()
            && !window.dirty_views.contains(&entity_id)
            && changed.all(but)
            && !window.refreshing
            && (self.of.is_some() || !window.in_cached_view)
            // Its ranges are of the frame before.
            && self.frame + 1 == window.frame_number
            && self.painted == self.frame
            && !self.cut
    }
}

/// What a view was laid out as: nothing yet where it may be reused.
#[derive(Default)]
#[doc(hidden)]
pub struct ViewLayout {
    element: Option<AnyElement>,
    /// Where its contents were laid out apart, the entities read and what was used for that.
    apart: Option<(FxHashSet<EntityId>, Range<PrepaintStateIndex>)>,
    /// How high it is, where its contents say so.
    height: Pixels,
    /// It stays as it was drawn until its turn.
    waits: bool,
    /// It was rendered to what shows the same as before, with the entities read for that: it stays as it was drawn,
    /// unless it lies elsewhere by now.
    same: Option<(AnyElement, FxHashSet<EntityId>)>,
    /// What that shows, by its number.
    shown: Option<u64>,
}

/// A view that news has out of date stays as it was drawn until its turn (`window/turns.rs`): since when it does and
/// through how many frames, and what changed meanwhile, for the views within it, which nobody asked.
struct Waits {
    since: Instant,
    frames: u32,
    changed: FxHashSet<EntityId>,
}

impl Waits {
    fn so_far(&self) -> (Instant, u32) {
        (self.since, self.frames)
    }
}

struct ViewElementCacheKey {
    bounds: Bounds<Pixels>,
    content_mask: ContentMask<Pixels>,
    text_style: TextStyle,
    opacity: f32,
}

#[cfg(not(gpui_hot_reload))]
#[inline]
fn render_view<V: View>(view: V, window: &mut Window, cx: &mut App) -> AnyElement {
    view.render(window, cx).into_any_element()
}

/// Every view and component render passes through this hot-patchable boundary, so the
/// patched code for that render and everything it calls runs on the next frame.
#[cfg(gpui_hot_reload)]
fn render_view<V: View>(view: V, window: &mut Window, cx: &mut App) -> AnyElement {
    #[inline(never)]
    fn render_view_impl<V: View>(view: V, window: &mut Window, cx: &mut App) -> AnyElement {
        view.render(window, cx).into_any_element()
    }

    subsecond::HotFn::current(render_view_impl::<V>).call((view, window, cx))
}

impl<V: View> Element for ViewElement<V> {
    type RequestLayoutState = ViewLayout;
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        let entity = || self.entity_id.map(ElementId::View);
        self.name.clone().or_else(entity)
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        #[cfg(debug_assertions)]
        return Some(self.source);

        #[cfg(not(debug_assertions))]
        return None;
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        if let Some(entity_id) = self.entity_id {
            // Stateful path: create a reactive boundary.
            #[cfg(feature = "profiler")]
            let start = window.window_profiler.begin_view();
            let view = &mut self.view;
            let layout = request_layout_view(
                entity_id,
                global_id,
                (self.keeps.as_ref(), &self.but_for),
                window,
                cx,
                &mut |window, cx| render_view(view.take().unwrap(), window, cx),
            );
            #[cfg(feature = "profiler")]
            window.window_profiler.end_view(
                start,
                self.view_type_name,
                crate::profiler::ViewPhase::RequestLayout,
            );
            layout
        } else {
            // Stateless path: isolate subtree via type name (no entity identity).
            request_layout_component(type_name::<V>(), window, cx, &mut |window, cx| {
                render_view(self.view.take().unwrap(), window, cx)
            })
        }
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        element: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        if let Some(entity_id) = self.entity_id {
            // Stateful path.
            #[cfg(feature = "profiler")]
            let start = window.window_profiler.begin_view();
            let prepainted = prepaint_view(
                entity_id,
                global_id,
                (self.keeps.as_ref(), &self.but_for),
                (self.stands, self.stays, self.slides, self.stretches),
                bounds,
                element,
                window,
                cx,
                &mut |window, cx| render_view(self.view.take().unwrap(), window, cx),
            );
            #[cfg(feature = "profiler")]
            window.window_profiler.end_view(
                start,
                self.view_type_name,
                crate::profiler::ViewPhase::Prepaint,
            );
            prepainted
        } else {
            // Stateless path: just prepaint the element.
            prepaint_component(type_name::<V>(), element, window, cx)
        }
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        element: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(entity_id) = self.entity_id {
            // Stateful path.
            #[cfg(feature = "profiler")]
            let start = window.window_profiler.begin_view();
            paint_view(
                entity_id,
                self.keeps.is_some(),
                global_id,
                element,
                window,
                cx,
            );
            #[cfg(feature = "profiler")]
            window.window_profiler.end_view(
                start,
                self.view_type_name,
                crate::profiler::ViewPhase::Paint,
            );
        } else {
            // Stateless path: just paint the element.
            paint_component(std::any::type_name::<V>(), element, window, cx);
        }
    }
}

/// A view that renders nothing
pub struct EmptyView;

impl Render for EmptyView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// What a view renders that is `width` wide and as high as it asks for: as in a column, where it takes
/// all of the width, which a flex box laid out by itself does not.
fn as_wide(width: Pixels, element: AnyElement) -> AnyElement {
    let column = div().flex().flex_col().w(width).child(element);
    column.into_any_element()
}

#[inline(never)]
fn request_layout_view(
    entity_id: EntityId,
    global_id: Option<&GlobalElementId>,
    (keeps, but_for): (Option<&Keeps>, &[EntityId]),
    window: &mut Window,
    cx: &mut App,
    render: &mut dyn FnMut(&mut Window, &mut App) -> AnyElement,
) -> (LayoutId, ViewLayout) {
    window.with_rendered_view(entity_id, |window| {
        let caching_disabled = window.is_inspector_picking(cx);
        match keeps {
            Some(Keeps::Styled(style, _)) if !caching_disabled => {
                let mut root_style = Style::default();
                root_style.refine(style);
                let layout_id = window.request_layout(root_style, None, cx);
                (layout_id, ViewLayout::default())
            }
            Some(Keeps::Measured(width, of)) if !caching_disabled => {
                let kept = window.kept_element_state::<ViewElementState>(global_id.unwrap());
                let waited = kept.and_then(|state| state.waits.as_ref());
                let state =
                    kept.filter(|state| state.of == Some(*of) && state.width == Some(*width));
                let is_current =
                    state.is_some_and(|state| state.is_current(entity_id, but_for, window));
                let is_late = !is_current
                    && state.is_some_and(|state| state.is_late(entity_id, but_for, window, cx));
                let is_told = state.is_some_and(|state| state.is_told(window));
                let so_far = waited.map(|own| own.so_far());
                let waits = is_late && !window.has_turn(so_far, is_told, cx);
                let known = state.filter(|_| is_current || waits);
                let (height, layout) = match known.map(|state| state.height) {
                    Some(height) => {
                        let layout = ViewLayout {
                            height,
                            waits,
                            ..ViewLayout::default()
                        };
                        (height, layout)
                    }
                    None => {
                        // What it showed, where it may stay as it was drawn for showing the same.
                        let every = |_: &EntityId| true;
                        let shown = state.filter(|state| {
                            let stands = state.is_current_but(entity_id, window, every);
                            stands && !state.missed && state.is_told(window)
                        });
                        let shown = shown.and_then(|state| Some((state.shown?, state.height)));
                        let changed = waited.map(|waits| waits.changed.clone());
                        let began = is_late.then(Instant::now);
                        let within = mem::replace(&mut window.in_cached_view, true);
                        let start = window.prepaint_index();
                        let ((element, height, shows, same), accessed_entities) = window
                            .with_changes(changed, |window| {
                                cx.detect_accessed_entities(|cx| {
                                    window.shown = None;
                                    let mut element = as_wide(*width, render(window, cx));
                                    let shows = window.shown.take();
                                    let same = shown.filter(|(shown, _)| Some(*shown) == shows);
                                    if let Some((_, height)) = same {
                                        return (element, height, shows, true);
                                    }
                                    let room = size(
                                        AvailableSpace::Definite(*width),
                                        AvailableSpace::MaxContent,
                                    );
                                    let height = element.layout_as_root(room, window, cx).height;
                                    (element, height, shows, false)
                                })
                            });
                        let measured = start..window.prepaint_index();
                        window.in_cached_view = within;
                        if let Some(began) = began {
                            window.took_turn(began.elapsed());
                        }
                        let layout = match same {
                            true => ViewLayout {
                                same: Some((element, accessed_entities)),
                                height,
                                shown: shows,
                                ..ViewLayout::default()
                            },
                            false => ViewLayout {
                                element: Some(element),
                                apart: Some((accessed_entities, measured)),
                                height,
                                shown: shows,
                                ..ViewLayout::default()
                            },
                        };
                        (height, layout)
                    }
                };
                let size = size((*width).into(), height.into());
                let root_style = Style {
                    size,
                    min_size: size,
                    flex_shrink: 0.,
                    ..Style::default()
                };
                (window.request_layout(root_style, None, cx), layout)
            }
            _ => {
                let mut element = render(window, cx);
                let layout_id = element.request_layout(window, cx);
                let layout = ViewLayout {
                    element: Some(element),
                    ..ViewLayout::default()
                };
                (layout_id, layout)
            }
        }
    })
}

#[inline(never)]
fn request_layout_component(
    name: &'static str,
    window: &mut Window,
    cx: &mut App,
    render: &mut dyn FnMut(&mut Window, &mut App) -> AnyElement,
) -> (LayoutId, ViewLayout) {
    window.with_id(ElementId::from(name), |window| {
        let mut element = render(window, cx);
        let layout_id = element.request_layout(window, cx);
        let layout = ViewLayout {
            element: Some(element),
            ..ViewLayout::default()
        };
        (layout_id, layout)
    })
}

#[inline(never)]
fn prepaint_view(
    entity_id: EntityId,
    global_id: Option<&GlobalElementId>,
    (keeps, but_for): (Option<&Keeps>, &[EntityId]),
    (stands, stays, slides, stretches): (bool, bool, Option<Pixels>, bool),
    bounds: Bounds<Pixels>,
    layout: &mut ViewLayout,
    window: &mut Window,
    cx: &mut App,
    render: &mut dyn FnMut(&mut Window, &mut App) -> AnyElement,
) -> Option<AnyElement> {
    window.set_view_id(entity_id);
    window.with_rendered_view(entity_id, |window| {
        let of = match keeps {
            Some(Keeps::Measured(_, of)) => Some(*of),
            Some(Keeps::Styled(_, of)) => *of,
            None => None,
        };
        let width = match keeps {
            Some(Keeps::Measured(width, _)) => Some(*width),
            _ => None,
        };
        let mut laid_out = layout.element.take();
        let caching_disabled = window.is_inspector_picking(cx);
        if (keeps.is_none() || caching_disabled)
            && let Some(mut element) = laid_out.take()
        {
            element.prepaint(window, cx);
            return Some(element);
        }

        // One within another that slides moves with it.
        let slides = slides.is_some_and(|most| bounds.size.height <= most);
        let slides = slides && !window.is_sliding();
        let whole = slides || stretches && !window.is_sliding();
        window.with_element_state::<ViewElementState, _>(
            global_id.unwrap(),
            |element_state, window| {
                let missed = element_state.as_ref().is_some_and(|state| state.missed);
                let stays = stays
                    && element_state.as_ref().is_some_and(|state| {
                        state.of == of && state.can_stand(window) && state.is_told(window)
                    });
                let mut same = layout.same.take();
                // One whose height its contents say was asked for that already, and had its turn or not.
                let asked = laid_out.is_some() || same.is_some() || layout.waits || width.is_some();
                let is_late = element_state.as_ref().is_some_and(|state| {
                    state.of == of
                        && !stays
                        && !state.is_current(entity_id, but_for, window)
                        && state.is_late(entity_id, but_for, window, cx)
                });
                let waited = element_state
                    .as_ref()
                    .and_then(|state| state.waits.as_ref());
                let so_far = waited.map(|own| own.so_far());
                let is_told = element_state
                    .as_ref()
                    .is_some_and(|state| state.is_told(window));
                let has_turn = !is_late || asked || window.has_turn(so_far, is_told, cx);
                let waits = layout.waits || !has_turn;
                let changed = waited.map(|waits| waits.changed.clone());
                let content_mask = window.content_mask();
                let text_style = window.text_style();
                let opacity = window.element_opacity();

                // Where it lies elsewhere, how what it drew comes there. Within a view that slides,
                // which is drawn again, it is where it was, and another part of it may show: that is
                // known of one alone that was drawn within such a view.
                let clip = window.slide_clip;
                let slide = element_state.as_ref().and_then(|state| {
                    let was = &state.cache_key;
                    let stays = was.bounds == bounds && was.content_mask == content_mask;
                    let can = match window.is_sliding() {
                        true => stays && state.clip.is_some() && state.clip != clip,
                        false => {
                            slides && state.whole && was.bounds.size == bounds.size && !stays
                        }
                    };
                    let (from, to) = (was.bounds.origin, bounds.origin);
                    can.then(|| window.slide(from, to, &state.prepaint_range))?
                });

                // Opacity is compared by bits so that a NaN opacity still matches itself
                // and the view keeps using its cache.
                if laid_out.is_none()
                    && let Some(mut element_state) = element_state
                    && (slide.is_some()
                        || element_state.cache_key.bounds == bounds
                            && element_state.cache_key.content_mask == content_mask
                            && element_state.clip == clip)
                    && element_state.cache_key.opacity.to_bits() == opacity.to_bits()
                    && element_state.width == width
                    && (stands && element_state.can_stand(window)
                        || stays
                        || waits
                        || same.is_some()
                        || element_state.of == of
                            && !element_state.missed
                            && element_state.is_current(entity_id, but_for, window))
                {
                    if let Some((_, accessed)) = same.take() {
                        // It was rendered just now, and shows what it did.
                        element_state.waits = None;
                        element_state.accessed_entities.extend(accessed);
                    } else if waits {
                        let changed = window.changed_entities.iter();
                        let changed = changed.filter(|id| {
                            element_state.accessed_entities.contains(*id) && !but_for.contains(id)
                        });
                        let own = element_state.waits.get_or_insert_with(|| {
                            Box::new(Waits {
                                since: cx.background_executor().now(),
                                frames: 0,
                                changed: FxHashSet::default(),
                            })
                        });
                        own.frames += 1;
                        own.changed.extend(changed.copied());
                        window.wait_for_turn(entity_id);
                    } else {
                        let is_current = element_state.is_current(entity_id, but_for, window);
                        element_state.missed |= !is_current;
                    }
                    element_state.frame = window.frame_number;
                    let measured = window.reuse_measured(element_state.measured.clone());
                    let laid_out = TakenOver {
                        from: mem::replace(&mut element_state.measured, measured.clone()),
                        to: measured.start,
                    };
                    let prepaint_start = window.prepaint_index();
                    window.reuse_prepaint(element_state.prepaint_range.clone(), slide.as_ref());
                    let is_recut = window.is_sliding();
                    element_state.slid |= slide.is_some() && !is_recut;
                    element_state.recut |= slide.is_some() && is_recut;
                    element_state.cache_key.bounds = bounds;
                    element_state.cache_key.content_mask = content_mask;
                    element_state.clip = clip;
                    // One that is to stay as it was drawn is not drawn anew for that, nor what is in it.
                    let goes_by_place = !stands && !stays;
                    if (element_state.slid || element_state.recut) && goes_by_place {
                        let noted = (element_state.slid, element_state.is_in_sight());
                        window.note_slid(entity_id, slide.is_some(), noted);
                    }
                    let told = element_state.a11y_nodes.take();
                    let before = told.as_ref().map(ViewNodes::told_in);
                    let by = slide.as_ref().map(|slide| slide.by).unwrap_or_default();
                    let scale = window.scale_factor();
                    element_state.a11y_nodes = window.a11y.retell(told, by, scale);
                    if stands {
                        // It is not what the window goes by any more, and what is has yet to come.
                        window.a11y.lacks();
                    }
                    let prepainted = TakenOver {
                        from: element_state.prepaint_range.clone(),
                        to: prepaint_start.clone(),
                    };
                    let frame = window.frame_number;
                    let told = element_state.a11y_nodes.as_ref();
                    // Those within it that slid before are out of date until they are drawn anew.
                    let mut slid = Vec::new();
                    window.change_taken_over(&prepainted.from, |within: &mut ViewElementState| {
                        let around = (&laid_out, &prepainted);
                        let told = (before.as_ref(), told);
                        within.taken_over(frame, around, told, (slide.as_ref(), is_recut));
                        let moved = within.slid || within.recut;
                        if moved && within.frame == frame && goes_by_place {
                            slid.push((within.entity, (within.slid, within.is_in_sight())));
                        }
                    });
                    for (view, noted) in slid {
                        window.note_slid(view, false, noted);
                    }
                    element_state.slide = slide;
                    cx.entities
                        .extend_accessed(element_state.accessed_entities.iter().copied());
                    let prepaint_end = window.prepaint_index();
                    element_state.prepaint_range = prepaint_start..prepaint_end;

                    return (None, element_state);
                }

                let began = is_late.then(Instant::now);
                let within = mem::replace(&mut window.in_cached_view, true);
                let refreshing = window.refreshing;
                window.refreshing |= missed;
                let prepaint_start = window.prepaint_index();
                let a11y_start = window.a11y.begin_view();
                let (rendered, read) = same.unzip();
                let mut shown = layout.shown;
                let mut height = layout.height;
                let (element, mut accessed_entities) = window.with_changes(changed, |window| {
                    window.sliding(whole, bounds, |window| {
                        cx.detect_accessed_entities(|cx| match laid_out {
                            Some(mut element) => {
                                element.prepaint_at(bounds.origin, window, cx);
                                element
                            }
                            None => {
                                let mut element = rendered.unwrap_or_else(|| {
                                    window.shown = None;
                                    let element = render(window, cx);
                                    shown = window.shown.take();
                                    match width {
                                        Some(width) => as_wide(width, element),
                                        None => element,
                                    }
                                });
                                // It was to stay as it was drawn, and be as high, but could not where it came to lie.
                                let high = match layout.waits {
                                    true => AvailableSpace::MaxContent,
                                    false => bounds.size.height.into(),
                                };
                                let room = size(bounds.size.width.into(), high);
                                let came = element.layout_as_root(room, window, cx);
                                if layout.waits {
                                    height = came.height;
                                }
                                element.prepaint_at(bounds.origin, window, cx);
                                element
                            }
                        })
                    })
                });
                accessed_entities.extend(read.into_iter().flatten());
                let mut measured = prepaint_start.clone()..prepaint_start.clone();
                if let Some((accessed, used)) = layout.apart.take() {
                    accessed_entities.extend(accessed);
                    measured = used;
                }
                if let Some(began) = began {
                    window.took_turn(began.elapsed());
                }
                if height != layout.height {
                    // What it stands in is laid out by how high it was: again, before the frame shows.
                    window.defer(cx, move |_, cx| cx.notify(entity_id));
                }

                let prepaint_end = window.prepaint_index();
                window.in_cached_view = within;
                window.refreshing = refreshing;
                let a11y_nodes = window.a11y.end_view(a11y_start);
                if stands {
                    window.a11y.lacks();
                }

                (
                    Some(element),
                    ViewElementState {
                        entity: entity_id,
                        of,
                        frame: window.frame_number,
                        painted: 0,
                        width,
                        height,
                        measured,
                        accessed_entities,
                        a11y_nodes,
                        missed: false,
                        cut: false,
                        waits: None,
                        shown,
                        whole,
                        scale: None,
                        shown_in: Bounds::default(),
                        slid: false,
                        slide: None,
                        recut: false,
                        clip,
                        painted_clip: None,
                        prepaint_range: prepaint_start..prepaint_end,
                        paint_range: PaintIndex::default()..PaintIndex::default(),
                        cache_key: ViewElementCacheKey {
                            bounds,
                            content_mask,
                            text_style,
                            opacity,
                        },
                    },
                )
            },
        )
    })
}

#[inline(never)]
fn prepaint_component(
    name: &'static str,
    layout: &mut ViewLayout,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let mut element = layout.element.take().unwrap();
    window.with_id(ElementId::from(name), |window| {
        element.prepaint(window, cx);
    });
    Some(element)
}

#[inline(never)]
fn paint_view(
    entity_id: EntityId,
    cached: bool,
    global_id: Option<&GlobalElementId>,
    element: &mut Option<AnyElement>,
    window: &mut Window,
    cx: &mut App,
) {
    window.with_rendered_view(entity_id, |window| {
        let caching_disabled = window.is_inspector_picking(cx);
        if cached && !caching_disabled {
            window.with_element_state::<ViewElementState, _>(
                global_id.unwrap(),
                |element_state, window| {
                    let mut element_state = element_state.unwrap();

                    let paint_start = window.paint_index();
                    let opacity = window.element_opacity();
                    let scale = window.element_scale();
                    // What is scaled is clipped as that shows it, of which its own mask says nothing.
                    let mask = window.content_mask();
                    let is_cut = scale.is_none() && mask != element_state.cache_key.content_mask;
                    let clip = window.slide_clip;
                    let shown_in = window.shown_in();

                    // Prepaint can only predict the opacity paint applies: an ancestor's
                    // hover or drag-over style depends on this frame's hit test, which
                    // isn't known until prepaint finishes. The key records what was
                    // actually painted, and output replayed under a different opacity is
                    // redrawn on the next frame.
                    if let Some(element) = element {
                        let within = mem::replace(&mut window.in_cached_view, true);
                        let (whole, bounds) = (element_state.whole, element_state.cache_key.bounds);
                        let ((), accessed_entities) = window.sliding(whole, bounds, |window| {
                            cx.detect_accessed_entities(|cx| element.paint(window, cx))
                        });
                        element_state.accessed_entities.extend(accessed_entities);
                        window.in_cached_view = within;
                        element_state.cache_key.opacity = opacity;
                    } else {
                        let paint_range = element_state.paint_range.clone();
                        let mut slide = element_state.slide.take();
                        let shown = slide.as_ref().map(|slide| slide.clip);
                        let painted = element_state.painted_clip;
                        let was = element_state.scale;
                        let by = slide.as_ref().map(|slide| slide.scene.by);
                        let by = by.unwrap_or_default();
                        let mut stretched = None;
                        // Where it is seen now what was seen of it before.
                        let mut to = ElementScale::moves(by);
                        let is_scaled = was.is_some() || scale.is_some();
                        if is_scaled {
                            // Within what is scaled it is moved by as much as that shows of it, and has
                            // the room that has as it paints.
                            slide = None;
                            let change = ElementScale::change(was, by, scale);
                            let has_other_room = element_state.shown_in != shown_in;
                            stretched = change.or(has_other_room.then_some(ElementScale::SAME));
                            to = change.unwrap_or(ElementScale::SAME);
                        } else if clip.is_some() && shown.or(painted) != clip {
                            slide = Some(window.shows_within_clip(slide));
                        }
                        let room = slide.as_ref().map(|slide| (slide.clip, slide.scene.clip));
                        let room = room.or(stretched.map(|_| (clip.unwrap_or(mask), shown_in)));
                        window.reuse_paint(paint_range.clone(), slide.as_ref(), stretched, is_cut);
                        let repainted = TakenOver {
                            from: paint_range,
                            to: paint_start.clone(),
                        };
                        let frame = window.frame_number;
                        let goes = by != Point::default() || to != ElementScale::SAME;
                        window.change_repainted(
                            &repainted.from,
                            |within: &mut ViewElementState| {
                                if within.frame == frame && within.painted + 1 == frame {
                                    within.paint_range = repainted.moves(&within.paint_range);
                                    within.painted = frame;
                                    // What it is seen by at another size went along, and it is seen
                                    // elsewhere than it lies where what it is in is.
                                    if is_scaled && goes && within.scale.is_none() {
                                        within.scale = Some(ElementScale::SAME);
                                    }
                                    within.scale = within.scale.map(|own| own.went(by, to));
                                    within.cut |= is_cut;
                                    if let Some((clip, shown_in)) = room {
                                        within.painted_clip = Some(clip);
                                        within.shown_in = shown_in;
                                    }
                                }
                            },
                        );
                        if element_state.cache_key.opacity.to_bits() != opacity.to_bits() {
                            window.request_animation_frame();
                        }
                    }

                    element_state.scale = scale;
                    element_state.shown_in = shown_in;
                    let paint_end = window.paint_index();
                    element_state.paint_range = paint_start..paint_end;
                    element_state.painted = window.frame_number;
                    element_state.cut = is_cut;
                    element_state.painted_clip = clip;

                    ((), element_state)
                },
            )
        } else {
            element.as_mut().unwrap().paint(window, cx);
        }
    });
}

#[inline(never)]
fn paint_component(
    name: &'static str,
    element: &mut Option<AnyElement>,
    window: &mut Window,
    cx: &mut App,
) {
    window.with_id(ElementId::Name(name.into()), |window| {
        element.as_mut().unwrap().paint(window, cx);
    });
}

#[cfg(test)]
mod tests {
    use crate::{
        AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, StyleRefinement,
        Styled as _, TestAppContext, Window, div, px,
    };
    use std::{cell::Cell, rc::Rc};

    /// What stays by its number is drawn again for another number alone, whatever it read changed and however the
    /// window is refreshed, and leaves nothing that assistive technology has yet to be told.
    #[crate::test]
    fn what_stays_goes_by_its_number_alone(cx: &mut TestAppContext) {
        struct Part(Entity<u32>, Rc<Cell<usize>>);

        impl Render for Part {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                self.1.set(self.1.get() + 1);
                div().size_full().child(self.0.read(cx).to_string())
            }
        }

        struct Page {
            part: Entity<Part>,
            of: u64,
            stays: bool,
            top: f32,
        }

        impl Render for Page {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let style = StyleRefinement::default().w(px(100.)).h(px(20.));
                let part = self
                    .part
                    .clone()
                    .cached_while(style, self.of)
                    .stays(self.stays)
                    .slides();
                div().size_full().pt(px(self.top)).child(part)
            }
        }

        let (reads, drawn) = (cx.new(|_| 0), Rc::<Cell<usize>>::default());
        let (page, cx) = cx.add_window_view(|_, cx| Page {
            part: cx.new(|_| Part(reads.clone(), drawn.clone())),
            of: 1,
            stays: true,
            top: 0.,
        });
        for is_told in [false, true] {
            if is_told {
                cx.simulate_accessibility_activation();
                cx.run_until_parked();
            }
            // One that told nobody yet is drawn once for that.
            let before = drawn.get();
            for _ in 0..3 {
                reads.update(cx, |count, cx| {
                    *count += 1;
                    cx.notify();
                });
                cx.run_until_parked();
                cx.update(|window, _| window.refresh());
                cx.run_until_parked();
            }
            assert_eq!(drawn.get(), before, "told: {is_told}");
            assert!(!cx.update(|window, _| window.has_yet_to_tell()));
            page.update(cx, |page, cx| {
                page.of += 1;
                cx.notify();
            });
            cx.run_until_parked();
            assert_eq!(drawn.get(), before + 1, "it has another number");
        }
        // Moved it is as it was drawn, and nothing waits for it to be drawn anew once it rests.
        let before = drawn.get();
        for top in [4., 8.] {
            page.update(cx, |page, cx| {
                page.top = top;
                cx.notify();
            });
            cx.run_until_parked();
        }
        for _ in 0..8 {
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
        assert_eq!(drawn.get(), before);
        assert!(!cx.update(|window, _| window.waits_for_rest()));
        // Without that it is drawn as anything else it reads changes.
        page.update(cx, |page, _| page.stays = false);
        let before = drawn.get();
        reads.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(drawn.get(), before + 1);
    }
}
