//! Only running activity animates. Preserve layout while rows move over a
//! disappearing item, and draw its old label without any interactive children.
use super::{Row, View, field, groups::Outcome, live, tool_icon, ui::body};
use crate::appearance::*;
use gpui_kit::*;
use serde_json::Value;
#[cfg(not(target_family = "wasm"))]
use std::time::Instant;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Duration,
};
#[cfg(target_family = "wasm")]
use web_time::Instant;

const FOLD: Duration = Duration::from_millis(260);

fn band(position: f32, phase: f32) -> f32 {
    let t = (phase / 0.6).clamp(0., 1.);
    let left = -0.3 + 0.8 * (1. - (std::f32::consts::PI * t).cos());
    0.74 + 0.26 * (1. - (left - position).abs() / 0.3).max(0.)
}
/// Animate just the action verb. One text run keeps a single accessible
/// label, with no overlay intercepting input or entering the clipboard.
struct Verb(SharedString);
impl Render for Verb {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let text = self.0.clone();
        let n = text.chars().count().max(1) as f32;
        div().flex_none().max_w_full().truncate().child(
            StyledText::new(text.clone()).with_animation(
                "verb",
                Animation::new(Duration::from_millis(2400))
                    .repeat_synced()
                    .with_max_fps(30.),
                move |view, t| {
                    let ink = rgb(palette().txt);
                    view.with_highlights(text.char_indices().enumerate().map(|(i, (offset, c))| {
                        let alpha = band((i as f32 + 0.5) / n, t);
                        (
                            offset..offset + c.len_utf8(),
                            HighlightStyle {
                                color: Some(ink.opacity(alpha).into()),
                                ..Default::default()
                            },
                        )
                    }))
                },
            ),
        )
    }
}

#[derive(Default)]
struct Layout {
    order: Vec<String>,
    heights: Vec<Pixels>,
    leaving: Vec<(String, Pixels)>,
    shifts: HashMap<String, Pixels>,
    started: Option<Instant>,
}
impl Layout {
    fn update(&mut self, keys: impl Iterator<Item = String>, gap: Pixels, now: Instant) -> f32 {
        let keys = keys.collect::<Vec<_>>();
        if keys != self.order {
            let remaining: HashSet<_> = keys.iter().map(String::as_str).collect();
            let mut at = px(0.);
            let mut shift = px(0.);
            self.leaving.clear();
            self.shifts.clear();
            for (name, h) in self.order.iter().zip(&self.heights) {
                if !remaining.contains(name.as_str()) {
                    self.leaving.push((name.clone(), at));
                    shift += *h + gap;
                } else if shift > px(0.) {
                    self.shifts.insert(name.clone(), shift);
                }
                at += *h + gap;
            }
            self.order = keys;
            self.heights.clear();
            self.started = (!self.leaving.is_empty()).then_some(now);
        }
        let Some(started) = self.started else {
            return 0.;
        };
        let delta = now.saturating_duration_since(started);
        if delta >= FOLD {
            self.started = None;
            self.leaving.clear();
            self.shifts.clear();
            return 0.;
        }
        (1. - delta.as_secs_f32() / FOLD.as_secs_f32()).powi(3)
    }
}

pub(super) fn enter(row: Div, key: SharedString, motion: bool, counted: bool) -> AnyElement {
    if !motion {
        return row.into_any_element();
    }
    row.relative()
        .with_animation(key, Animation::new(FOLD), move |row, t| {
            let fade = (1. - t).powi(3);
            row.opacity(1. - if counted { 0.65 * fade } else { fade })
                .top(zoom_px(if counted { 4. } else { 6. }) * fade)
        })
        .into_any_element()
}

impl View<'_, '_> {
    pub(super) fn shimmer(&mut self, id: &str, verb: &str) -> AnyElement {
        let key = SharedString::from(self.scope.id(&format!("verb:{id}")));
        let state = self
            .w
            .use_keyed_state(key, self.cx, |_, _| Verb(verb.to_owned().into()));
        if &*state.read(self.cx).0 != verb {
            state.update(self.cx, |v, cx| {
                v.0 = verb.to_owned().into();
                cx.notify()
            });
        }
        state.into_any_element()
    }
    pub(super) fn live_stack(
        &mut self,
        key: &str,
        part: usize,
        items: &mut Vec<(String, Div)>,
        tools: &[&Value],
        rows: &mut Vec<Row>,
    ) {
        if items.is_empty() {
            return;
        }
        let motion = self.style.motion && !self.cx.reduce_motion();
        let gap = zoom_px(2.);
        let mut stack = body().gap(gap).relative();
        let id = SharedString::from(self.scope.id(&format!("stack:{part}:{key}")));
        let state = motion.then(|| {
            let l = self.w.use_keyed_state(id.clone(), self.cx, |_, _| {
                Rc::new(RefCell::new(Layout::default()))
            });
            l.read(self.cx).clone()
        });
        let mut layout = state.as_ref().map(|l| l.borrow_mut());
        let fade = layout.as_mut().map_or(0., |l| {
            l.update(
                items.iter().map(|(name, _)| name.clone()),
                gap,
                Instant::now(),
            )
        });
        for (name, content) in items.drain(..) {
            let shift = layout
                .as_ref()
                .and_then(|l| l.shifts.get(&name))
                .copied()
                .unwrap_or_default();
            let line = body()
                .relative()
                .top(shift * fade)
                .id(SharedString::from(name))
                .child(enter(content, "appear".into(), motion, false));
            stack = stack.child(line);
        }
        if fade > 0.
            && let Some(l) = &layout
        {
            self.w.request_animation_frame();
            let calls: HashMap<_, _> = tools.iter().map(|t| (field(t, "id"), *t)).collect();
            for (name, at) in &l.leaving {
                let Some((_, tool)) = name.split_once(':') else {
                    continue;
                };
                let Some(t) = calls.get(tool) else { continue };
                let action = live::label(
                    t,
                    Outcome::tool(t, self.status),
                    self.folder(),
                    false,
                    false,
                    studio_domain::millis() as i64,
                );
                let mark = tool_icon(&action.icon, 16., palette().muted);
                stack = stack.child(
                    row()
                        .absolute()
                        .top(*at - zoom_px(10.) * (1. - fade))
                        .left_0()
                        .w_full()
                        .gap(zoom_px(8.))
                        .opacity(fade * fade)
                        .child(mark)
                        .child(super::activity::command_label(action, None, false)),
                );
            }
        }
        drop(layout);
        if let Some(state) = state {
            stack = stack.on_children_prepainted(move |bounds, _, _| {
                let mut place = state.borrow_mut();
                if bounds.len() >= place.order.len() {
                    let n = place.order.len();
                    place.heights.clear();
                    place
                        .heights
                        .extend(bounds.iter().take(n).map(|b| b.size.height));
                }
            });
        }
        rows.push(Row::View(body().child(stack.id(id))));
    }
}

#[cfg(test)]
mod tests {
    use super::{FOLD, Instant, Layout, band, px};
    #[test]
    fn active_then_paused_band_and_measured_folding_keep_the_anchor() {
        assert_eq!(band(0.5, 0.), 0.74);
        assert_eq!(band(0.5, 0.3), 1.);
        assert_eq!(band(0.9, 0.7), 0.74);
        let mut state = Layout::default();
        let now = Instant::now();
        let keys = |s: &str| {
            s.chars()
                .map(|ch| ch.to_string())
                .collect::<Vec<_>>()
                .into_iter()
        };
        assert_eq!(state.update(keys("abcd"), px(2.), now), 0.);
        state.heights = vec![px(32.), px(30.), px(28.), px(36.)];
        assert_eq!(state.update(keys("ad"), px(2.), now), 1.);
        assert_eq!(
            state.leaving,
            [("b".to_owned(), px(34.)), ("c".to_owned(), px(66.))]
        );
        assert_eq!(state.shifts["d"], px(62.));
        assert!(!state.shifts.contains_key("a"));
        assert_eq!(state.update(keys("ad"), px(2.), now + FOLD), 0.);
        assert!(state.shifts.is_empty() && state.leaving.is_empty());
    }
}
