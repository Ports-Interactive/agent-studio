//! How the chats of the lists look, chosen by what each way comes to: any number of them at once for what works,
//! what ended or asks, what was read and the light beside it; and the color of every state, all at once or one by one.
use super::{
    bench::Bench,
    parts::Of,
    samples::{Sample, Worn},
    shots::{Cut, shot},
};
use crate::{
    kit::{El, el, icon, slider},
    look::{
        self,
        arranged::{Arranged, Edge},
        ways::{AtWork, Hue, Hues, LIT, Mark, Read, SETS, Way},
    },
    sidebar::{Shape, Sizes},
};
use gpui_kit::{Context, SharedString, Window};
use serde_json::{Value, json};

/// How large a row is drawn beside the way it shows, of what it is.
const TIMES: f32 = 0.7;
/// What the color of the names of chats at work is called.
const NAMES: &str = "Name at work";

/// The chats that show the ways of a state.
fn shown(of: Of) -> &'static [&'static str] {
    match of {
        Of::Work => &["phone", "flicker"],
        Of::Mark | Of::Light => &["forecast", "map"],
        Of::Read => &["forecast", "names"],
    }
}

/// The chats that show whole rows: each way there is for one to stand.
pub(super) const FEW: &[&str] = &[
    "phone", "map", "forecast", "flicker", "words", "names", "server",
];

/// How high those are together in the look `own`, with the room around them.
pub(super) fn few_high(own: &Arranged) -> f32 {
    const AROUND: f32 = 20.;
    let (sizes, way) = (Sizes::of(own), &own.row.way);
    // Three of them ended or ask, and what was read keeps its marks where the look has that.
    let saying = match (way.marks(Mark::Says), way.reads(Read::Same)) {
        (false, _) => 0,
        (true, false) => 3,
        (true, true) => 4,
    };
    let high = |shape, count: usize| sizes.high(shape) * count as f32;
    high(Shape::Chat, FEW.len() - saying) + high(Shape::Saying, saying) + AROUND
}

fn now(own: &Arranged, of: Of) -> Vec<String> {
    let value = own.value();
    let words = look::arranged::at(&value, of.path()).and_then(Value::as_array);
    let words = words.into_iter().flatten().filter_map(Value::as_str);
    words.map(str::to_owned).collect()
}

/// `own` with this way alone, and with nothing beside it that would hide what it does.
fn alone(own: &Arranged, of: Of, word: &str) -> Arranged {
    let mut own = own.with(of.path(), json!([word]));
    match of {
        Of::Mark => own.row.way.light.clear(),
        Of::Light => own.row.way.mark.clear(),
        _ => {}
    }
    own
}

/// How high the rows of `of` are in the look `own`, with the room around them.
fn high(own: &Arranged, of: Of) -> f32 {
    let sizes = Sizes::of(own);
    // What asks and what ended says so under its name where the look has that.
    let says = matches!(of, Of::Mark | Of::Light) && own.row.way.marks(Mark::Says);
    let row = match says {
        true => sizes.high(Shape::Saying),
        false => sizes.high(Shape::Chat),
    };
    (row * 2. + 10.) * TIMES
}

/// The box that is ticked where a way is on.
fn tick() -> El {
    el("span.d-tick").child(icon("check", 11.))
}

impl Bench {
    /// The ways of one state, any number of them at once.
    pub(super) fn ways(&mut self, of: Of, window: &mut Window, cx: &mut Context<Self>) -> Vec<El> {
        let on = now(&look::chosen(cx), of);
        let settled = self.settled();
        let mut cards = Vec::new();
        for (word, name) in of.all() {
            let is_on = on.iter().any(|own| own == word);
            let picture = {
                let own = alone(&settled, of, word);
                let cut = Cut::Times {
                    times: TIMES,
                    high: high(&own, of),
                };
                let id = format!("way/{}/{word}", of.path());
                let worn = Worn::of(&own, cx);
                shot(id, Sample::Few(shown(of)), &worn, cut, window, cx)
            };
            let mut to = on.clone();
            match is_on {
                true => to.retain(|own| own != word),
                false => to.push(word.into()),
            }
            let card = el("button.card-way")
                .key(SharedString::from(format!("choice/{}/{word}", of.path())))
                .pressed(is_on)
                .says(name)
                .child(el("span.d-cap").child(name).child(tick()))
                .child(picture)
                .press(move |_, _, cx| look::set(of.path(), json!(to), cx));
            cards.push(card);
        }
        let mut all = vec![el("div.d-cards").children(cards)];
        if of == Of::Light {
            all.push(Self::knobs(window, cx));
        }
        all
    }

    /// From where the light comes, how strong it is and how far it goes.
    fn knobs(window: &mut Window, cx: &mut Context<Self>) -> El {
        let own = look::chosen(cx);
        let way = &own.row.way;
        let sides = [
            (Edge::Left, "From the left"),
            (Edge::Right, "From the right"),
        ];
        let sides = sides.map(|(side, name)| {
            let on = way.sides.contains(&side);
            el("button")
                .key(SharedString::from(format!(
                    "choice/row.way.sides/{}",
                    side.word()
                )))
                .pressed(on)
                .child(name)
                .press(move |_, _, cx| look::change(cx, |own| turn(&mut own.row.way, side)))
        });
        let [least, most] = LIT.map(f64::from);
        let mut slide = |path: &'static str, name: &'static str, now: f32| {
            let put = move |to: f64, cx: &mut gpui_kit::App| {
                look::drift(cx, |own| *own = own.with(path, to.into()));
            };
            let range = [least, most, 5.];
            let key = format!("choice/{path}");
            el("label.slide")
                .child(el("span").child(name).child(el("b").child(now.to_string())))
                .child(slider(key, name, now.into(), range, put, window, cx))
        };
        let strength = slide("row.way.power", "Strength", way.power);
        let reach = slide("row.way.reach", "Reach", way.reach);
        el("div.knobs")
            .class_if(way.light.is_empty(), "is-off")
            .child(
                el("div.tabs.evenly")
                    .role("group")
                    .says("From")
                    .children(sides),
            )
            .child(strength)
            .child(reach)
    }

    /// The color of every state: several at once, or one by one.
    pub(super) fn states(cx: &mut Context<Self>) -> Vec<El> {
        let own = look::chosen(cx);
        let mode = own.theme(look::mode(cx), &look::themes(cx)).look().base;
        let way = &own.row.way;
        let colors = way.colors;
        let set = |hues: Hues| {
            move |cx: &mut gpui_kit::App| {
                look::change(cx, |own| own.row.way.colors = hues);
            }
        };
        let sets = SETS.iter().map(|own| {
            // What was read has a color of its own in none of them.
            let hues = own.all();
            let dots = own
                .hues
                .map(|hue| el("i").style(format!("background:{}", hue.css(mode))));
            let put = set(hues);
            el("button")
                .key(SharedString::from(format!(
                    "choice/row.way.colors/{}",
                    own.name
                )))
                .pressed(colors == hues)
                .child(el("span.dots5").children(dots))
                .child(el("span").child(own.name))
                .press(move |_, _, cx| put(cx))
        });
        type Puts = fn(&mut Hues, Hue);
        let states: [(&'static str, Hue, Puts); 8] = [
            ("Working", colors.work, |own, hue| own.work = hue),
            (NAMES, colors.name(), |own, hue| {
                own.name = (hue != own.work).then_some(hue);
            }),
            (AtWork::Sweep.name(), colors.sweep(), |own, hue| {
                own.sweep = (hue != own.work).then_some(hue);
            }),
            ("Waiting", colors.wait, |own, hue| own.wait = hue),
            ("Finished", colors.done, |own, hue| own.done = hue),
            ("Read", colors.read(), |own, hue| {
                own.read = (hue != own.done).then_some(hue);
            }),
            ("Question", colors.asks, |own, hue| own.asks = hue),
            ("Failed", colors.bad, |own, hue| own.bad = hue),
        ];
        // Nothing shows the color of names, or of the light over them, where the look has neither.
        let is_off = |state: &str| match state {
            NAMES => !way.works(AtWork::Tint) && !way.works(AtWork::Full),
            state => state == AtWork::Sweep.name() && !way.works(AtWork::Sweep),
        };
        let rows = states.map(|(state, now, puts)| {
            let hues = Hue::ALL.iter().map(|hue| {
                let mut to = colors;
                puts(&mut to, *hue);
                let put = set(to);
                let key = format!("choice/{state}/{}", hue.word()).to_lowercase();
                el("button")
                    .key(SharedString::from(key))
                    .title(hue.name())
                    .says(format!("{state}: {}", hue.name().to_lowercase()))
                    .pressed(now == *hue)
                    .child(el("i").style(format!("background:{}", hue.css(mode))))
                    .press(move |_, _, cx| put(cx))
            });
            el("div")
                .class_if(is_off(state), "is-off")
                .role("group")
                .says(state)
                .child(el("span").child(state))
                .child(el("p").children(hues))
        });
        vec![
            el("div.d-sets").children(sets),
            el("div.hues").children(rows),
        ]
    }
}

/// Has the light of `way` come from `side` too, or no longer: it comes from one at least.
fn turn(way: &mut Way, side: Edge) {
    let other = match side {
        Edge::Left => Edge::Right,
        Edge::Right => Edge::Left,
    };
    match way.sides.contains(&side) {
        true => way.sides = vec![other],
        false => way.sides = Edge::ALL.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_light_comes_from_one_side_at_least() {
        let mut way = Way::first();
        assert_eq!(way.sides, [Edge::Right]);
        turn(&mut way, Edge::Right);
        assert_eq!(way.sides, [Edge::Left]);
        turn(&mut way, Edge::Right);
        assert_eq!(way.sides, [Edge::Left, Edge::Right]);
    }

    /// Whatever is chosen besides, the picture of a way shows that one.
    #[test]
    fn each_way_is_drawn_by_itself() {
        let own = Arranged::default();
        for of in [Of::Work, Of::Mark, Of::Read, Of::Light] {
            for (word, _) in of.all() {
                let alone = alone(&own, of, word);
                assert_eq!(now(&alone, of), [word]);
                assert!(high(&alone, of) > 20.);
            }
        }
        assert!(alone(&own, Of::Light, "wash").row.way.mark.is_empty());
        let says = alone(&own, Of::Mark, "says");
        assert!(high(&says, Of::Mark) > high(&own, Of::Mark));
    }
}
