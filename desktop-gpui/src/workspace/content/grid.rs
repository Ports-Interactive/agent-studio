//! Only painted slots own visible WebViews. Masking and placement happen
//! after list virtualization and layout, in logical window coordinates.
use super::*;
use studio_surfaces::{Bounds as Region, Look, Scroll};

fn region(b: Bounds<Pixels>) -> Region {
    let x = f32::from(b.origin.x).round() as i32;
    let y = f32::from(b.origin.y).round() as i32;
    Region::new(
        x,
        y,
        (f32::from(b.right()).round() as i32).saturating_sub(x),
        (f32::from(b.bottom()).round() as i32).saturating_sub(y),
    )
}
fn style(visual: bool) -> Look {
    let mut look = if palette().dark {
        Look::dark()
    } else {
        Look::light()
    };
    let family = if visual { chat_px(1.) } else { ui_px(1.) };
    let corners = f32::from(radius(8.)) / zoom();
    let card = f32::from(radius(10.)) / zoom();
    let mut rules = crate::appearance::frame_font_rules(visual);
    if !code_features().0.is_empty() {
        rules.push_str("code,pre,kbd,samp{font-variant-ligatures:none}");
    }
    if visual {
        rules.push_str(&format!("body{{line-height:{}}}button,.btn{{border-radius:{corners}px}}.card{{border-radius:{card}px}}",line_spacing()));
    } else {
        rules.push_str(&format!(
            "button,input,select,textarea{{border-radius:{corners}px}}"
        ));
    }
    look.scale = Some(f32::from(family).into());
    look.colors = Some(frame_colors());
    look.rules = Some(rules);
    look
}

#[derive(Default)]
pub(super) struct Slot {
    pub doc: Option<Rc<Document>>,
    pub error: Option<String>,
    pub loaded: bool,
    pub height: Option<f32>,
    pub duration: Option<u64>,
    pub places: Vec<Scroll>,
    pub selected: Option<usize>,
    pub bounds: Option<Region>,
    look: Option<Look>,
}

#[derive(Default)]
pub(super) struct Grid {
    pub slots: HashMap<Key, Slot>,
    pub visible: HashSet<Key>,
    painted: HashSet<Key>,
    dormant: std::collections::VecDeque<Key>,
    pub focus: Option<Key>,
    pub playing: Option<Key>,
}
impl Grid {
    fn place(&mut self, engine: &Surfaces, doc: Rc<Document>, bounds: Region) {
        if bounds.visible_rect().is_none() {
            return;
        }
        let key = &doc.key;
        let slot = self.slots.entry(key.clone()).or_default();
        let changed = slot
            .doc
            .as_ref()
            .is_none_or(|old| !Rc::ptr_eq(old, &doc) && !old.data.same_page(&doc.data));
        let presenting = changed
            && slot
                .doc
                .as_ref()
                .is_some_and(|old| old.data.same_card(&doc.data));
        // Revisions of the same authored artifact inherit its reading place.
        // Never share positions with an unrelated document reusing a slot.
        if changed
            && slot
                .doc
                .as_ref()
                .is_some_and(|before| !before.same_reader(&doc))
            && matches!(doc.data, Content::Artifact { .. } | Content::Visual { .. })
        {
            slot.places.clear();
        }
        // Update request routing even if the web document is still current.
        slot.doc = Some(doc.clone());
        if changed {
            let opened = engine.open(key.clone(), doc.data.clone());
            slot.error = opened.err();
            if !presenting {
                slot.loaded = false;
                slot.bounds = None;
            }
            slot.selected = None;
            if !slot.places.is_empty() {
                engine.set_scroll(key, slot.places.clone());
            }
        }
        if slot.error.is_some() {
            return;
        }
        let visual = matches!(doc.data, Content::Visual { .. });
        if visual || matches!(doc.data, Content::Screen { .. } | Content::Files { .. }) {
            let look = style(visual);
            if changed || slot.look.as_ref() != Some(&look) {
                // Compare the lightweight rules on each layout. Encode and attach
                // the selected faces only when a surface actually needs an update.
                let mut payload = look.clone();
                crate::appearance::append_frame_fonts(
                    visual,
                    payload.rules.get_or_insert_with(String::new),
                );
                if let Err(e) = engine.set_look(key, payload) {
                    slot.error = Some(e);
                    return;
                }
                slot.look = Some(look);
            }
        }
        self.painted.insert(key.clone());
        if slot.bounds != Some(bounds) {
            slot.bounds = Some(bounds);
            engine.place(key, bounds);
        }
    }
    pub fn playback(&mut self, key: Key, playing: bool) {
        if playing {
            self.playing = Some(key);
        } else if self.playing.as_ref() == Some(&key) {
            self.playing = None;
        }
    }
    pub fn end(&mut self, engine: &Surfaces) {
        self.dormant.retain(|k| {
            !self.painted.contains(k) && self.slots.get(k).is_some_and(|slot| slot.doc.is_some())
        });
        for key in self.visible.difference(&self.painted) {
            engine.hide(key);
            if let Some(slot) = self.slots.get_mut(key) {
                slot.bounds = None;
                if slot.doc.as_ref().is_some_and(|doc| doc.data.can_embed()) {
                    self.dormant.push_back(key.clone());
                }
            }
            if self.focus.as_ref() == Some(key) {
                self.focus = None;
            }
        }
        // Bound *idle renderer* memory independently of the number of files.
        // All painted panes remain live. Keep geometry after eviction so
        // scrolling back to a dormant card doesn't move the reader.
        while self.dormant.len() > 8 {
            let Some(idle) = self
                .dormant
                .iter()
                .position(|key| Some(key) != self.playing.as_ref())
            else {
                break;
            };
            if let Some(key) = self.dormant.remove(idle)
                && let Some(slot) = self.slots.get_mut(&key)
            {
                engine.close(&key);
                slot.doc = None;
                slot.loaded = false;
                slot.error = None;
                slot.selected = None;
                slot.look = None;
            }
        }
        std::mem::swap(&mut self.visible, &mut self.painted);
        self.painted.clear();
    }
}
impl Studio {
    pub(in crate::workspace) fn finish_viewers(&self) -> impl FnOnce(Option<&mut Value>) + use<> {
        let views = &self.ws().content;
        let grid = views.grid.clone();
        let engine = views.engine.clone();
        let active = self.ws().inspect.as_ref().map(|_| self.ws().active.clone());
        let reader = views.reader.clone();
        move |probe| {
            reader.finish();
            if let Some(engine) = engine {
                grid.borrow_mut().end(&engine);
            }
            // The visible set belongs to this paint. Sampling it during the
            // previous layout gives a stale frame for a newly closed view.
            if let (Some(report), Some(active)) = (probe, active) {
                let grid = grid.borrow();
                let target = &mut report["viewer"];
                target["visible"] = json!(grid.visible.len());
                target["playing"] = json!(
                    grid.playing.as_ref().and_then(|key| grid
                        .slots
                        .get(key)?
                        .doc
                        .as_ref()
                        .map(|doc| &doc.title))
                );
                target["loaded"] = json!(
                    grid.visible
                        .iter()
                        .filter(|k| grid.slots.get(k).is_some_and(|slot| slot.loaded))
                        .count()
                );
                target["errors"] = json!(
                    grid.slots
                        .iter()
                        .filter(|(k, item)| (k.chat == active || grid.visible.contains(*k))
                            && item.error.is_some())
                        .count()
                );
                target["cards"]=json!(grid.visible.iter().filter_map(|k|{
                    let slot=grid.slots.get(k)?;
                    let doc=slot.doc.as_ref().filter(|d|d.data.inline())?;
                    Some(json!({"name":doc.title,"loaded":slot.loaded,"bounds":slot.bounds?.visible_rect()?,"focused":grid.focus.as_ref()==Some(k)}))
                }).collect::<Vec<_>>());
                target["frames"] = json!(
                    grid.visible
                        .iter()
                        .filter_map(|k| grid.slots.get(k)?.bounds?.visible_rect())
                        .collect::<Vec<_>>()
                );
            }
        }
    }

    pub(super) fn viewport(&self, doc: Rc<Document>, panel: bool, cx: &Context<Self>) -> Div {
        let p = palette();
        let ws = self.ws();
        let views = &ws.content;
        let grid = views.grid.clone();
        let radius = if panel
            && doc.is_page()
            && views
                .modal
                .as_ref()
                .is_some_and(|pane| pane.doc.key == doc.key)
            && views.download_status(&doc).is_none()
        {
            f32::from(views.inner_radius()).round() as i32
        } else {
            0
        };
        let frame = center()
            .w_full()
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden();
        let Some(engine) = views.engine.clone() else {
            return frame.child(label("Viewer unavailable.", 12., p.muted));
        };
        let (error, loaded) = grid
            .borrow()
            .slots
            .get(&doc.key)
            .filter(|slot| {
                slot.doc.as_ref().is_some_and(|old| {
                    Rc::ptr_eq(old, &doc) || old.data.same_card(&doc.data) || *old == doc
                })
            })
            .map(|slot| (slot.error.clone(), slot.loaded))
            .unwrap_or_default();
        if let Some(error) = error {
            return frame.child(
                col()
                    .p(zoom_px(16.))
                    .gap(zoom_px(8.))
                    .items_center()
                    .child(label(error, 13., p.muted))
                    .child(self.pill(
                        format!("retry-{}", doc.key.id),
                        "Retry",
                        false,
                        cx,
                        move |s, _, _| s.restart_document(&doc.key),
                    )),
            );
        }
        let mut blocked = self.drawer
            || ws.panel.is_some()
            || ws.media.preview.is_some()
            || self.drag != 0
            || ws.time_overlay()
            || ws.inspecting_context(cx)
            || ws.repos.view.read(cx).overlay_visible()
            || ws.revisions.view.read(cx).visible()
            || self.transcript_layer().is_some()
            || self.capacity_open(cx)
            || ws.library_overlay();
        #[cfg(target_family = "wasm")]
        {
            blocked |= self.install_open();
        }
        if !panel {
            blocked |= views.modal.is_some() || views.cover;
        }
        frame
            .when(!loaded, |d| d.child(spinning(self.motion, p.muted)))
            .when(!blocked, |d| {
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let mask = window
                                .content_mask()
                                .bounds
                                .intersect(&window.fully_visible_bounds());
                            let frame = region(bounds)
                                .clipped_to(region(mask))
                                .rounded_bottom(radius);
                            grid.borrow_mut().place(&engine, doc, frame);
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
    }
}
#[cfg(test)]
mod tests {
    use super::{Grid, Key, region};
    use gpui_kit::{Bounds, point, px, size};
    #[test]
    fn a_late_pause_never_releases_the_new_sound() {
        let mut grid = Grid::default();
        let first = Key::new("c", "one");
        let next = Key::new("c", "two");
        grid.playback(first.clone(), true);
        grid.playback(next.clone(), true);
        grid.playback(first, false);
        assert_eq!(grid.playing.as_ref(), Some(&next));
        grid.playback(next, false);
        assert!(grid.playing.is_none());
    }

    #[test]
    fn clip_does_not_change_document_width() {
        let full = region(Bounds::new(
            point(px(15.3), px(-30.)),
            size(px(120.), px(300.)),
        ));
        let mask = region(Bounds::new(point(px(0.), px(10.)), size(px(128.), px(50.))));
        assert_eq!(
            full.clipped_to(mask).visible_rect(),
            Some((15, 10, 113, 50))
        );
        assert_eq!(full.visible_rect(), Some((15, -30, 120, 300)));
    }
}
