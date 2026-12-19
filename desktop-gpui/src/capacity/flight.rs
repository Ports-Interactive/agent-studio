//! A temporary GPUI layer animates only the wire. The underlying rows change
//! once at delivery, and once again when the provider consumes its message.
use super::*;
use pc::flight::{End, Flight, Point as WirePoint};
use std::rc::Rc;

pub struct MailLane {
    ends: HashMap<String, End>,
    edge: f64,
}
impl MailLane {
    /// List coordinates include padding, virtual rows and fractional scrolling.
    /// Only participating rows need to be supplied, even for a very large list.
    pub fn new<'a>(
        scroll: &UniformListScrollHandle,
        height: Pixels,
        rows: impl Iterator<Item = (usize, &'a str, bool, bool)>,
    ) -> Self {
        let scroll = scroll.0.borrow().base_handle.clone();
        let bounds = scroll.bounds();
        let pos = |value: Pixels| f64::from(f32::from(value));
        let mut ends = HashMap::new();
        if bounds.size.width > px(0.) && bounds.size.height > px(0.) {
            for (index, id, pinned, active) in rows {
                let left = bounds.left() + if pinned { px(0.) } else { zoom_px(16.) };
                let x = if active {
                    left
                } else {
                    left + control_px(7.) - zoom_px(1.)
                };
                let top = bounds.top() + scroll.offset().y + height * index as f32;
                let end = End::row(
                    pos(x),
                    pos(left),
                    pos(top),
                    pos(height - zoom_px(1.)),
                    pos(bounds.top()),
                    pos(bounds.bottom()),
                );
                ends.entry(id.to_string()).or_insert(end);
            }
        }
        Self {
            ends,
            edge: pos(bounds.left() - zoom_px(8.)),
        }
    }
}
#[derive(Default)]
struct Layer {
    journeys: Vec<Rc<Journey>>,
}
struct Journey {
    id: u64,
    start: Instant,
    path: Flight,
}
impl EventEmitter<u64> for Layer {}
impl Layer {
    fn send(&mut self, id: u64, path: Flight, cx: &mut Context<Self>) {
        let arrives = path.arrives;
        let clear = path.total - path.arrives + 40;
        let journey = Rc::new(Journey {
            id,
            path,
            start: Instant::now(),
        });
        self.journeys.push(journey.clone());
        cx.spawn(async move |weak, app| {
            app.background_executor()
                .timer(Duration::from_millis(arrives))
                .await;
            let ok = weak.update(app, |layer, cx| {
                let exists = layer.journeys.iter().any(|j| Rc::ptr_eq(j, &journey));
                if exists {
                    cx.emit(journey.id)
                }
                exists
            });
            if !matches!(ok, Ok(true)) {
                return;
            }
            app.background_executor()
                .timer(Duration::from_millis(clear))
                .await;
            let _ = weak.update(app, |layer, cx| {
                layer.journeys.retain(|j| !Rc::ptr_eq(j, &journey));
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
fn point_at(p: WirePoint) -> Point<Pixels> {
    point(px(p.x as f32), px(p.y as f32))
}
impl Render for Layer {
    fn render(&mut self, w: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let active = self
            .journeys
            .iter()
            .filter(|f| f.start.elapsed().as_millis() < f.path.total.into())
            .cloned()
            .collect::<Vec<_>>();
        if !active.is_empty() {
            w.request_animation_frame();
        }
        let color = palette().accent_strong;
        canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                for journey in active {
                    let frame = journey
                        .path
                        .frame(journey.start.elapsed().as_secs_f64() * 1000.);
                    if let Some((first, tail)) = frame.points.split_first() {
                        let mut builder = PathBuilder::stroke(px(journey.path.line as f32));
                        builder.move_to(point_at(*first));
                        for p in tail {
                            builder.line_to(point_at(*p))
                        }
                        if let Ok(path) = builder.build() {
                            w.paint_path(path, rgb(color))
                        }
                    }
                    if frame.opacity <= 0. {
                        continue;
                    }
                    let centre = point_at(frame.head);
                    for (radius, opacity) in [
                        (8.5, 0.05),
                        (6.5, 0.09),
                        (4.8, 0.15),
                        (3.5, 0.22),
                        (2.5, 1.),
                    ] {
                        let alpha = (frame.opacity * opacity * 255.).round() as u32;
                        let r = zoom_px(radius);
                        let diameter = size(r * 2., r * 2.);
                        let bounds = Bounds::new(centre - point(r, r), diameter);
                        w.paint_quad(fill(bounds, rgba((color << 8) | alpha)).corner_radii(r));
                    }
                }
            },
        )
        .size_full()
    }
}

pub(super) struct Transit {
    layer: Entity<Layer>,
    seen: HashSet<u64>,
    flown: HashSet<u64>,
    previous: HashSet<String>,
    arriving: HashSet<String>,
    fading: HashMap<String, Instant>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Envelope<'a> {
    InFlight,
    Delivered,
    Read(&'a str),
}

fn envelope<'a>(
    cards: &pc::Projection,
    ids: &[&'a str],
    arriving: &HashSet<String>,
    fading: &HashMap<String, Instant>,
    motion: bool,
) -> Option<Envelope<'a>> {
    let mut delivery = None;
    for &id in ids {
        if cards.chats.get(id).is_some_and(|c| c.unread.is_some()) {
            // An unread message on any member keeps the group's envelope
            // visible while a second one travels toward a different member.
            if !motion || !arriving.contains(id) {
                return Some(Envelope::Delivered);
            }
            delivery = Some(Envelope::InFlight);
        } else if motion && delivery.is_none() && fading.contains_key(id) {
            delivery = Some(Envelope::Read(id));
        }
    }
    delivery
}

impl Transit {
    pub(super) fn pending(&self) -> usize {
        self.arriving.len()
    }
    pub(super) fn new(cx: &mut Context<Capacity>) -> Self {
        let layer = cx.new(|_| Layer::default());
        cx.subscribe(&layer, |s, _, id: &u64, cx| {
            if s.mail.seen.contains(id) && s.mail.flown.insert(*id) {
                s.mail.arriving = s
                    .state
                    .visible()
                    .arriving(&s.mail.flown, millis())
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                cx.notify()
            }
        })
        .detach();
        Self {
            layer,
            seen: HashSet::new(),
            flown: HashSet::new(),
            previous: HashSet::new(),
            arriving: HashSet::new(),
            fading: HashMap::new(),
        }
    }
    pub(super) fn clear(&mut self, cx: &mut Context<Capacity>) {
        self.layer.update(cx, |layer, cx| {
            layer.journeys.clear();
            cx.notify()
        });
        self.fading.clear();
        self.arriving.clear();
        self.flown.clear();
        self.previous.clear();
        self.seen.clear();
    }
    pub(super) fn envelope(
        &self,
        cards: &pc::Projection,
        ids: &[&str],
        motion: bool,
    ) -> Option<AnyElement> {
        let tint = palette().accent_strong;
        let state = envelope(cards, ids, &self.arriving, &self.fading, motion)?;
        let Envelope::Read(id) = state else {
            return Some(
                div()
                    .opacity(if state == Envelope::InFlight { 0. } else { 1. })
                    .child(icon("pc-mail", 14., tint))
                    .into_any_element(),
            );
        };
        Some(
            div()
                .with_animation(
                    SharedString::from(format!("mail-read-{id}")),
                    Animation::new(Duration::from_millis(360)),
                    move |d, t| {
                        let fade = (1. - t).powi(3);
                        let u = 1. - fade;
                        let scale = 1. + 0.3 * u;
                        let transform = Transformation::translate(point(px(0.), zoom_px(-7. * u)))
                            .with_scaling(size(scale, scale))
                            .with_alpha(fade);
                        d.child(icon("pc-mail", 14., tint).with_transformation(transform))
                    },
                )
                .into_any_element(),
        )
    }
}
impl Capacity {
    pub fn mail_keys(&self, cx: &App) -> HashSet<&str> {
        if !self.shown || !self.motion || cx.reduce_motion() {
            return HashSet::new();
        }
        let now = millis();
        self.state
            .visible()
            .messages
            .iter()
            .filter(|m| {
                !self.mail.seen.contains(&m.id) && now.saturating_sub(m.sent_at) < pc::MAIL_FRESH_MS
            })
            .flat_map(|m| [m.from.as_str(), m.to.as_str()])
            .collect()
    }
    pub fn deliver_mail(&mut self, lane: Option<MailLane>, ratio: f32, cx: &mut Context<Self>) {
        let live = self.state.visible();
        let now = millis();
        let moving = self.shown && self.motion && !cx.reduce_motion();
        let ids = live.messages.iter().map(|m| m.id).collect::<HashSet<_>>();
        self.mail.flown.retain(|id| ids.contains(id));
        self.mail.seen.retain(|id| ids.contains(id));
        let mut current = HashSet::new();
        for item in &live.messages {
            current.insert(item.to.clone());
            self.mail.fading.remove(&item.to);
            if !self.mail.seen.insert(item.id) {
                continue;
            }
            let path = lane
                .as_ref()
                .filter(|_| moving && now.saturating_sub(item.sent_at) < pc::MAIL_FRESH_MS)
                .and_then(|lane| {
                    Flight::new(
                        lane.ends.get(&item.from).copied(),
                        lane.ends.get(&item.to).copied(),
                        ratio.into(),
                        lane.edge,
                    )
                });
            if let Some(path) = path {
                self.mail
                    .layer
                    .update(cx, |layer, cx| layer.send(item.id, path, cx))
            } else {
                self.mail.flown.insert(item.id);
            }
        }
        let stamp = Instant::now();
        let mut fade = false;
        for id in self.mail.previous.difference(&current) {
            if moving && !self.mail.arriving.contains(id) {
                self.mail.fading.insert(id.clone(), stamp);
                fade = true;
            }
        }
        self.mail.previous = current;
        self.mail.arriving = live
            .arriving(&self.mail.flown, now)
            .into_iter()
            .map(str::to_owned)
            .collect();
        if fade {
            cx.spawn(async move |weak, app| {
                app.background_executor()
                    .timer(Duration::from_millis(360))
                    .await;
                let _ = weak.update(app, |s, cx| {
                    s.mail.fading.retain(|_, at| *at != stamp);
                    cx.notify();
                });
            })
            .detach();
        }
    }
}

pub fn mail_overlay(view: &Entity<Capacity>, cx: &App) -> Option<Div> {
    let s = view.read(cx);
    (s.available()
        && s.shown
        && s.motion
        && !cx.reduce_motion()
        && !s.mail.layer.read(cx).journeys.is_empty())
    .then(|| {
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(s.mail.layer.clone())
    })
}
#[cfg(test)]
mod tests {
    use super::{Envelope::*, Instant, envelope};
    use std::collections::{HashMap, HashSet};
    use studio_capacity::{Cards, Projection};

    #[test]
    fn group_keeps_its_delivered_envelope_across_overlapping_flights() {
        let mut cards = Projection::default();
        let ids = ["leader", "worker", "peer"];
        let mut arriving = HashSet::from([String::from("worker")]);
        let fading = HashMap::from([(String::from("peer"), Instant::now())]);
        let unread = || Cards {
            unread: Some("Message".into()),
            ..Default::default()
        };
        let read = |cards: &Projection, arriving: &HashSet<String>, motion| {
            envelope(cards, &ids, arriving, &fading, motion)
        };
        assert_eq!(read(&cards, &arriving, true), Some(Read("peer")));
        assert_eq!(read(&cards, &arriving, false), None);
        cards.chats.insert("worker".into(), unread());
        assert_eq!(read(&cards, &arriving, true), Some(InFlight));
        assert_eq!(read(&cards, &arriving, false), Some(Delivered));
        cards.chats.insert("peer".into(), unread());
        assert_eq!(read(&cards, &arriving, true), Some(Delivered));
        arriving.insert("peer".into());
        assert_eq!(read(&cards, &arriving, true), Some(InFlight));
        arriving.remove("worker");
        assert_eq!(read(&cards, &arriving, true), Some(Delivered));
    }
}
