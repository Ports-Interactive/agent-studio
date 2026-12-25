//! What Taffy lays out, with lengths that add a share of what they go by and pixels, as CSS `calc()`
//! does. Taffy's own tree takes those for nothing, so its algorithms run over this view of it, which
//! keeps what they find.
use crate::{
    Calc, CalcSum,
    util::{length_to_device_pixels, uses_browser_layout},
};
use gpui_util::collections::FxHashMap;
use slotmap::{DefaultKey, KeyData, SecondaryMap};
use taffy::{
    AvailableSpace, BlockContext, CacheTree, CalcHandle, DetailedGridInfo, DetailedLayoutInfo,
    Display, Layout, LayoutBlockContainer, LayoutContainingBlock, LayoutFlexboxContainer,
    LayoutGridContainer, LayoutInput, LayoutOutput, LayoutPartialTree, NodeId, RunMode, Style,
    TaffyTree, TraversePartialTree, TraverseTree,
};

/// The lengths of one kind or another a tree goes by, each once, in device pixels.
#[derive(Default)]
pub(crate) struct Calcs {
    known: FxHashMap<[u32; 5], CalcHandle>,
    all: Vec<Calc>,
}

impl Calcs {
    /// What Taffy knows `calc` by.
    pub fn handle(&mut self, calc: Calc, scale_factor: f32) -> CalcHandle {
        let scaled = |sum: CalcSum| CalcSum {
            share: sum.share,
            pixels: length_to_device_pixels(sum.pixels, scale_factor),
        };
        let (kind, one, other, calc) = match calc {
            Calc::Sum(sum) => {
                let sum = scaled(sum);
                (0, sum, CalcSum::default(), Calc::Sum(sum))
            }
            Calc::Least(one, other) => {
                let (one, other) = (scaled(one), scaled(other));
                (1, one, other, Calc::Least(one, other))
            }
            Calc::Most(one, other) => {
                let (one, other) = (scaled(one), scaled(other));
                (2, one, other, Calc::Most(one, other))
            }
            // Those that go by what is in a box are Taffy's own.
            by_content => (3, CalcSum::default(), CalcSum::default(), by_content),
        };
        let [a, b, c, d] = [one.share, one.pixels, other.share, other.pixels].map(f32::to_bits);
        let all = &mut self.all;
        *self.known.entry([kind, a, b, c, d]).or_insert_with(|| {
            all.push(calc);
            // Never zero, and with the last three bits free, as Taffy asks.
            CalcHandle::from_bits((all.len() as u64) << 3)
        })
    }

    pub fn resolve(&self, handle: CalcHandle, basis: f32) -> f32 {
        let of = |sum: CalcSum| sum.share * basis + sum.pixels;
        match self.all[(handle.to_bits() >> 3) as usize - 1] {
            Calc::Sum(sum) => of(sum),
            Calc::Least(one, other) => of(one).min(of(other)),
            Calc::Most(one, other) => of(one).max(of(other)),
            Calc::MinContent | Calc::MaxContent | Calc::FitContent => 0.,
        }
    }
}

/// What layout found of a node.
pub(crate) struct Found {
    pub layout: Layout,
    /// How far beneath its top its first line of text stands, if it has one.
    pub baseline: Option<f32>,
    hoisted: Vec<NodeId>,
    info: DetailedLayoutInfo,
}

impl Default for Found {
    fn default() -> Self {
        Self {
            layout: Layout::new(),
            baseline: None,
            hoisted: Vec::new(),
            info: DetailedLayoutInfo::None,
        }
    }
}

pub(crate) struct LayoutView<'t, Measure> {
    pub taffy: &'t mut TaffyTree,
    pub found: &'t mut SecondaryMap<DefaultKey, Found>,
    pub calcs: &'t Calcs,
    pub measure: Measure,
}

fn key(id: NodeId) -> DefaultKey {
    KeyData::from_ffi(id.into()).into()
}

impl<Measure> LayoutView<'_, Measure> {
    fn style(&self, id: NodeId) -> &Style {
        self.taffy.style(id).expect("a node of the tree")
    }

    fn found(&mut self, id: NodeId) -> &mut Found {
        let key = key(id);
        if !self.found.contains_key(key) {
            self.found.insert(key, Found::default());
        }
        &mut self.found[key]
    }
}

impl<Measure> LayoutView<'_, Measure>
where
    Measure: FnMut(LayoutInput, NodeId, &Style) -> LayoutOutput,
{
    fn lay_out(
        &mut self,
        id: NodeId,
        input: LayoutInput,
        block: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        if input.run_mode == RunMode::PerformHiddenLayout {
            return taffy::compute_hidden_layout(self, id);
        }
        let output = taffy::compute_cached_layout(self, id, input, |view, id, input| {
            let display = view.style(id).display;
            let mut output = match (display, view.child_count(id) > 0) {
                (Display::None, _) => taffy::compute_hidden_layout(view, id),
                (Display::Block, true) => taffy::compute_block_layout(view, id, input, block),
                (Display::FlowRoot, true) => taffy::compute_block_layout(view, id, input, None),
                (Display::Flex, true) => taffy::compute_flexbox_layout(view, id, input),
                (Display::Grid, true) => {
                    let mut input = input;
                    // A grid is as high as its rows ask for, however much room is left below it, as
                    // the height a box is laid out in never is one to browsers.
                    let free = matches!(input.available_space.height, AvailableSpace::Definite(_));
                    if uses_browser_layout() && input.known_dimensions.height.is_none() && free {
                        input.available_space.height = AvailableSpace::MaxContent;
                    }
                    taffy::compute_grid_layout(view, id, input)
                }
                (_, false) => {
                    let style = view.taffy.style(id).expect("a node of the tree");
                    (view.measure)(input, id, style)
                }
            };
            if input.run_mode == RunMode::PerformLayout {
                taffy::compute_oof_layout(view, id, &mut output);
            }
            output
        });
        if input.run_mode == RunMode::PerformLayout {
            self.found(id).baseline = output.baselines.first;
        }
        output
    }
}

impl<Measure> TraversePartialTree for LayoutView<'_, Measure> {
    type ChildIter<'a>
        = <TaffyTree as TraversePartialTree>::ChildIter<'a>
    where
        Self: 'a;

    #[inline(always)]
    fn child_ids(&self, id: NodeId) -> Self::ChildIter<'_> {
        self.taffy.child_ids(id)
    }

    #[inline(always)]
    fn child_count(&self, id: NodeId) -> usize {
        self.taffy.child_count(id)
    }

    #[inline(always)]
    fn get_child_id(&self, id: NodeId, index: usize) -> NodeId {
        self.taffy.get_child_id(id, index)
    }
}

impl<Measure> TraverseTree for LayoutView<'_, Measure> {}

impl<Measure> CacheTree for LayoutView<'_, Measure> {
    fn cache_get(&self, id: NodeId, input: &LayoutInput) -> Option<LayoutOutput> {
        self.taffy.cache_get(id, input)
    }

    fn cache_store(&mut self, id: NodeId, input: &LayoutInput, output: LayoutOutput) {
        self.taffy.cache_store(id, input, output);
    }

    fn cache_clear(&mut self, id: NodeId) {
        self.taffy.cache_clear(id);
    }
}

impl<Measure> LayoutPartialTree for LayoutView<'_, Measure>
where
    Measure: FnMut(LayoutInput, NodeId, &Style) -> LayoutOutput,
{
    type CoreContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;

    type CustomIdent = String;

    #[inline(always)]
    fn get_core_container_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }

    #[inline(always)]
    fn resolve_calc_value(&self, handle: CalcHandle, basis: f32) -> f32 {
        self.calcs.resolve(handle, basis)
    }

    #[inline(always)]
    fn set_unrounded_layout(&mut self, id: NodeId, layout: &Layout) {
        self.found(id).layout = *layout;
    }

    #[inline(always)]
    fn compute_child_layout(&mut self, id: NodeId, input: LayoutInput) -> LayoutOutput {
        self.lay_out(id, input, None)
    }
}

impl<Measure> LayoutContainingBlock for LayoutView<'_, Measure>
where
    Measure: FnMut(LayoutInput, NodeId, &Style) -> LayoutOutput,
{
    type OofItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    #[inline(always)]
    fn get_oof_item_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }

    #[inline(always)]
    fn clear_hoisted_children(&mut self, id: NodeId) {
        self.found(id).hoisted.clear();
    }

    #[inline(always)]
    fn add_hoisted_children(&mut self, id: NodeId, hoisted: &[NodeId]) {
        self.found(id).hoisted.extend_from_slice(hoisted);
    }

    #[inline(always)]
    fn get_detailed_layout_info(&self, id: NodeId) -> &DetailedLayoutInfo {
        // A node may have been a grid in the frame before and be another element's by now, which
        // the tracks found then are nothing to.
        match self.found.get(key(id)) {
            Some(found) if self.style(id).display == Display::Grid => &found.info,
            _ => &DetailedLayoutInfo::None,
        }
    }
}

impl<Measure> LayoutBlockContainer for LayoutView<'_, Measure>
where
    Measure: FnMut(LayoutInput, NodeId, &Style) -> LayoutOutput,
{
    type BlockContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type BlockItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    #[inline(always)]
    fn get_block_container_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }

    #[inline(always)]
    fn get_block_child_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }

    #[inline(always)]
    fn compute_block_child_layout(
        &mut self,
        id: NodeId,
        input: LayoutInput,
        block: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        self.lay_out(id, input, block)
    }
}

impl<Measure> LayoutFlexboxContainer for LayoutView<'_, Measure>
where
    Measure: FnMut(LayoutInput, NodeId, &Style) -> LayoutOutput,
{
    type FlexboxContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type FlexboxItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    #[inline(always)]
    fn get_flexbox_container_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }

    #[inline(always)]
    fn get_flexbox_child_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }
}

impl<Measure> LayoutGridContainer for LayoutView<'_, Measure>
where
    Measure: FnMut(LayoutInput, NodeId, &Style) -> LayoutOutput,
{
    type GridContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type GridItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    #[inline(always)]
    fn get_grid_container_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }

    #[inline(always)]
    fn get_grid_child_style(&self, id: NodeId) -> &Style {
        self.style(id)
    }

    #[inline(always)]
    fn set_detailed_grid_info(&mut self, id: NodeId, info: DetailedGridInfo) {
        self.found(id).info = DetailedLayoutInfo::Grid(Box::new(info));
    }
}
