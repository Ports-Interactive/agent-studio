//! Panes of a comparison that move together (`PaneSync` in src/lib/comparison.ts). In Free mode each
//! turns, pans and zooms on its own; Synced passes what the reader does to one pane to those of its
//! kind beside it: the models keep one camera, the images one zoom and position, and the views
//! another computer drew one turn.
use super::zoom;
use serde::{Deserialize, Serialize};

/// Where the camera of a model's scene stands and the point it looks at, in the frame every model is
/// placed in (`CameraView` in src/lib/model-scene.ts).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub position: [f64; 3],
    pub target: [f64; 3],
}

/// What a pane shows, as the panes beside it take it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaneView {
    Image(zoom::Shared),
    Model(Camera),
    /// One of the views another computer drew.
    Turn(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneKind {
    Image,
    Model,
    Turn,
}

impl PaneView {
    pub fn kind(&self) -> PaneKind {
        match self {
            Self::Image(_) => PaneKind::Image,
            Self::Model(_) => PaneKind::Model,
            Self::Turn(_) => PaneKind::Turn,
        }
    }
}

/// Which panes follow which. Panes are named by their place in the comparison.
#[derive(Clone, Debug)]
pub struct Sync {
    pub synced: bool,
    /// The pane the reader moved last of each kind, which leads when the views are synced again.
    leads: [Option<usize>; 3],
}

impl Default for Sync {
    /// Synced to begin with: a comparison looks at the same thing in each file.
    fn default() -> Self {
        Self::of(true)
    }
}

impl Sync {
    pub fn of(synced: bool) -> Self {
        Self {
            synced,
            leads: [None; 3],
        }
    }

    /// The reader moved `pane`. Answers whether the others of its kind follow it.
    pub fn moved(&mut self, pane: usize, kind: PaneKind) -> bool {
        self.leads[kind as usize] = Some(pane);
        self.synced
    }

    /// Whose view a pane drawn late takes, as an image still loading when the reader zoomed the one
    /// beside it.
    pub fn shares(&self, pane: usize, kind: PaneKind) -> Option<usize> {
        self.leads[kind as usize].filter(|lead| self.synced && *lead != pane)
    }

    /// Chooses Free or Synced. Answers the panes whose view the others of their kind take now.
    pub fn choose(&mut self, synced: bool) -> Vec<usize> {
        self.synced = synced;
        if !synced {
            return Vec::new();
        }
        self.leads.iter().flatten().copied().collect()
    }

    /// The panes a button acts on, given the kind each shows once it is drawn: all of them in Free
    /// mode, and synced one of each kind, the one moved last or else the first, which the others
    /// follow. That keeps them together exactly. One it does nothing to, as `can` says, leads none that it can do
    /// something to.
    pub fn acting(&self, kinds: &[Option<PaneKind>], can: impl Fn(usize) -> bool) -> Vec<usize> {
        let leads = |at: usize, kind: PaneKind| {
            let of = |at: &usize| kinds.get(*at) == Some(&Some(kind));
            let lead = self.leads[kind as usize].filter(of);
            let mut all = lead.into_iter().chain((0..kinds.len()).filter(of));
            let able = all.clone().find(|at| can(*at));
            able.or_else(|| all.next()) == Some(at)
        };
        let acts = |(at, kind): (usize, &Option<PaneKind>)| {
            // One not drawn yet takes the view the others share once it is.
            let acts = !self.synced || kind.is_none_or(|kind| leads(at, kind));
            acts.then_some(at)
        };
        kinds.iter().enumerate().filter_map(acts).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PaneKind::{Image, Model};

    #[test]
    fn a_move_passes_to_the_panes_of_its_kind_only_while_synced() {
        let mut sync = Sync::default();
        assert!(sync.moved(0, Image));
        sync.choose(false);
        assert!(!sync.moved(1, Image), "each pane on its own");
    }

    #[test]
    fn syncing_again_takes_the_view_of_the_pane_moved_last_of_each_kind() {
        let mut sync = Sync::default();
        sync.choose(false);
        for (pane, kind) in [(0, Image), (1, Image), (3, Model), (2, Model)] {
            sync.moved(pane, kind);
        }
        assert_eq!(sync.choose(true), [1, 2]);
        assert_eq!(Sync::default().choose(true), Vec::<usize>::new());
    }

    #[test]
    fn a_button_acts_on_every_pane_or_on_one_of_each_kind() {
        // Two images, a model, and one not drawn yet, which has no view to follow.
        let kinds = [Some(Image), Some(Image), Some(Model), None];
        let mut sync = Sync::default();
        let all = |_| true;
        assert_eq!(sync.acting(&kinds, all), [0, 2, 3]);
        // Where it does nothing to the first image the second leads, and where to neither the first does.
        assert_eq!(sync.acting(&kinds, |at| at != 0), [1, 2, 3]);
        assert_eq!(sync.acting(&kinds, |_| false), [0, 2, 3]);
        // The image the reader moved last leads.
        sync.moved(1, Image);
        assert_eq!(sync.acting(&kinds, all), [1, 2, 3]);
        // One that is no longer drawn leads nothing.
        sync.moved(3, Model);
        assert_eq!(sync.acting(&kinds, all), [1, 2, 3]);
        sync.choose(false);
        assert_eq!(sync.acting(&kinds, all), [0, 1, 2, 3]);
    }

    #[test]
    fn a_pane_drawn_late_takes_the_view_its_kind_shares() {
        let mut sync = Sync::default();
        assert_eq!(sync.shares(1, Image), None, "nothing moved yet");
        sync.moved(0, Image);
        assert_eq!(sync.shares(1, Image), Some(0));
        // Not the pane moved last itself, nor another kind.
        assert_eq!(sync.shares(0, Image), None);
        assert_eq!(sync.shares(2, Model), None);
        sync.choose(false);
        assert_eq!(sync.shares(1, Image), None);
    }
}
