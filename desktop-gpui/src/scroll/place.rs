//! Small, per-chat landmarks for reading position. All coordinates are measured
//! on GPUI's list layout, never estimated from line or item counts.
use super::*;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Default)]
pub(crate) struct Landmarks(Rc<RefCell<Vec<Mark>>>);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Site {
    Message(SharedString),
    Part(SharedString),
}

#[derive(Clone)]
struct Mark {
    site: Site,
    top: f32,
    bottom: f32,
}

#[derive(Clone, Default)]
pub(super) struct Page {
    marks: Vec<Mark>,
}

#[derive(Clone, Default)]
pub(super) struct Place {
    // A paragraph, control or call can temporarily be missing from a light
    // chat. Try the next enclosing region first and keep the original until
    // it becomes available, or the person takes over.
    anchors: Vec<(Site, f32)>,
}

impl Landmarks {
    fn register(&self, site: Site) -> impl IntoElement + use<> {
        let points = self.clone();
        canvas(
            move |bounds, _, _| {
                points.0.borrow_mut().push(Mark {
                    site,
                    top: f32::from(bounds.top()),
                    bottom: f32::from(bounds.bottom()),
                });
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
    }

    pub(crate) fn part<K: Into<SharedString>>(&self, key: K) -> impl IntoElement + use<K> {
        self.register(Site::Part(key.into()))
    }

    pub(crate) fn message(&self, id: &str) -> impl IntoElement + use<> {
        self.register(Site::Message(id.to_owned().into()))
    }

    pub(super) fn begin(&self) {
        self.0.borrow_mut().clear();
    }

    pub(super) fn read(&self, origin: f32) -> Page {
        let mut marks = self.0.take();
        for mark in &mut marks {
            mark.top -= origin;
            mark.bottom -= origin;
        }
        Page { marks }
    }
}

impl Page {
    fn region(&self, site: &Site) -> Option<&Mark> {
        self.marks.iter().rev().find(|m| m.site == *site)
    }

    pub(super) fn bottom(&self, last: &str) -> Option<f32> {
        self.marks
            .iter()
            .rev()
            .find(|m| matches!(&m.site, Site::Message(id) if id == last))
            .map(|m| m.bottom)
    }

    pub(super) fn read(&self) -> Place {
        let mut anchors = self
            .marks
            .iter()
            .filter(|m| m.bottom > 0. && m.bottom > m.top && m.top <= 0.)
            .collect::<Vec<_>>();
        // The deepest non-empty region reaching below the top edge comes
        // first. A message itself is the fallback for all its children.
        anchors.sort_by(|a, b| {
            b.top
                .total_cmp(&a.top)
                .then_with(|| a.bottom.total_cmp(&b.bottom))
                .then_with(|| {
                    matches!(a.site, Site::Message(_)).cmp(&matches!(b.site, Site::Message(_)))
                })
        });
        Place {
            anchors: anchors
                .into_iter()
                .map(|m| (m.site.clone(), m.top))
                .collect(),
        }
    }

    pub(super) fn clicked(&self, button: &str, summary: Option<&str>) -> Place {
        let mut place = self.read();
        if let Some(from) = self.region(&Site::Part(button.to_owned().into())) {
            let at = summary.unwrap_or(button);
            let site = Site::Part(at.to_owned().into());
            // Collapse from the bottom of a long history should leave its
            // header under the pointer. Do not replace a still visible top.
            let summary_hidden =
                summary.is_some() && self.region(&site).is_some_and(|m| m.bottom <= 0.);
            if summary.is_some() && !summary_hidden {
                return place;
            }
            let pos = if summary_hidden {
                0
            } else {
                place
                    .anchors
                    .iter()
                    .position(|(id, _)| matches!(id, Site::Message(_)))
                    .unwrap_or(place.anchors.len())
            };
            place.anchors.insert(pos, (site, from.top));
        }
        place
    }
}

impl Place {
    pub(super) fn message(&self) -> Option<&str> {
        self.anchors.iter().find_map(|(id, _)| match id {
            Site::Message(id) => Some(id.as_ref()),
            _ => None,
        })
    }

    pub(super) fn correction(&self, page: &Page, height: f32) -> Option<(f32, bool)> {
        let (depth, mark, target) = self
            .anchors
            .iter()
            .enumerate()
            .find_map(|(i, (id, target))| Some((i, page.region(id)?, *target)))?;
        let shortest = (height / 3. - (mark.bottom - mark.top)).min(0.);
        let offset = if depth == 0 && target + mark.bottom - mark.top > 0. {
            target
        } else {
            target.max(shortest)
        };
        Some((mark.top - offset, depth == 0))
    }
}

#[cfg(test)]
mod tests {
    use super::{Mark, Page, Site};

    fn page(data: &[(&str, f32, f32)]) -> Page {
        Page {
            marks: data
                .iter()
                .map(|&(id, top, bottom)| Mark {
                    site: if id == "row" {
                        Site::Message(id.to_owned().into())
                    } else {
                        Site::Part(id.to_owned().into())
                    },
                    top,
                    bottom,
                })
                .collect(),
        }
    }

    #[test]
    fn delayed_history_restores_the_deepest_surviving_region() {
        let full = page(&[
            ("row", -150., 340.),
            ("group", -40., 120.),
            ("answer", -13., 31.),
        ]);
        let place = full.read();
        assert_eq!(place.message(), Some("row"));
        let light = page(&[("row", -150., 90.)]);
        assert_eq!(place.correction(&light, 360.), Some((-30., false)));
        let rich = page(&[
            ("row", -120., 330.),
            ("group", -29., 230.),
            ("answer", 5., 220.),
        ]);
        assert_eq!(place.correction(&rich, 360.), Some((18., true)));
    }

    #[test]
    fn collapse_keeps_the_summary_in_place_or_puts_it_where_the_bottom_button_was() {
        let end = page(&[
            ("row", -620., 250.),
            ("head", -590., -565.),
            ("text", -6., 104.),
            ("close", 123., 150.),
        ]);
        let folded = page(&[("row", -620., -505.), ("head", -590., -565.)]);
        assert_eq!(
            end.clicked("close", Some("head")).correction(&folded, 300.),
            Some((-713., true))
        );
        let all = page(&[
            ("row", -20., 250.),
            ("head", 10., 35.),
            ("text", 72., 104.),
            ("close", 123., 150.),
        ]);
        let shorter = page(&[("row", -20., 152.), ("head", 10., 35.)]);
        assert_eq!(
            all.clicked("close", Some("head"))
                .correction(&shorter, 300.),
            Some((0., true))
        );
    }
}
