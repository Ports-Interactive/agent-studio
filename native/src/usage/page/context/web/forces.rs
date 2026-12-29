//! Where the dots of a web lie: each pushes the others away, those that are joined hold one another near, and all
//! of a group keep around one place. It goes on until it rests, and again as one of them is taken along.
use std::collections::{HashMap, HashSet};

pub type Point = (f32, f32);

/// How much slower it gets with each step, and from when it rests.
const COOLS: f32 = 0.0228;
const RESTS: f32 = 0.004;
/// How warm it is kept while a dot is held or others come, and gets as they make room for one that grew.
pub const HELD: f32 = 0.3;
const GREW: f32 = 0.12;
/// How little a dot goes in a step that nobody sees it go, and how many such steps of all of them are rest, though one
/// of them is held.
const STILL: f32 = 0.01;
const STEADY: u32 = 20;
/// For how many steps the pointer may rest before all about what it holds comes to rest as well, which some webs
/// would not by themselves: dots can go to and fro around one another for ever. And how much slower it gets with each
/// step from then on, so that nothing is drawn any more three seconds after the pointer moved.
const IDLE: u32 = 90;
const SOON: f32 = 0.05;
/// How much of its speed a dot keeps from one step to the next.
const KEEPS: f32 = 0.6;
/// How far a dot is felt by others, how strongly, and how far joined ones lie from one another.
const REACH: f32 = 150.;
const PUSHES: f32 = 46.;
const APART: f32 = 30.;
/// How strongly a group holds together, and the least room between two dots.
const HOLDS: f32 = 0.055;
const ROOM: f32 = 3.;
/// How strongly dots that are joined to none push one another away where a group has very many of them, and up to how
/// many of them do so as any other.
const LOOSE: f32 = 0.35;
const SOME: f32 = 30.;
/// How far two groups are from one another, and by how much more where all of them are shown smaller: a name has room
/// between them. About how large the room is that shows them, and how large they are shown at most.
const BETWEEN: [f32; 2] = [34., 14.];
const SHOWN: [f32; 3] = [880., 760., 1.5];
/// How much wider than high the groups are laid out together.
const WIDE: f32 = 1.55;
/// How many steps it takes to rest from the beginning.
const STEPS: usize = 320;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dot {
    pub at: Point,
    speed: Point,
    pub radius: f32,
    pub group: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Forces {
    pub dots: Vec<Dot>,
    /// Where each was a step ago, from where it is shown on its way.
    before: Vec<Point>,
    /// Two that are joined, by their places among the dots.
    pub links: Vec<(usize, usize)>,
    /// How many each is joined to.
    pub joined: Vec<usize>,
    /// How strongly each pushes others away.
    weights: Vec<f32>,
    /// Around where each group keeps, and about how far from there it reaches.
    centers: Vec<(Point, f32)>,
    /// The groups that move: one whose dot is taken along leaves the others alone.
    awake: Vec<bool>,
    warm: f32,
    /// The dot that is held, and where, and for how many steps it was held there.
    held: Option<(usize, Point)>,
    idle: u32,
    /// For how many steps nothing went anywhere.
    steady: u32,
}

/// About how far a group of dots reaches that together push as strongly as so many.
fn reach_of(weight: f32) -> f32 {
    26. + 15.5 * weight.sqrt()
}

/// Lays circles of these radii beside one another, so far `apart`, the first of the `order` in the middle. One that
/// `stood` somewhere stays there, or goes no further than it has to where one before it has grown into that.
fn packed(radii: &[f32], order: &[usize], stood: &[Option<Point>], apart: f32) -> Vec<Point> {
    let mut placed: Vec<(Point, f32)> = Vec::new();
    let mut out = vec![(0., 0.); radii.len()];
    for at in order.iter().copied() {
        let radius = radii[at];
        let is_free = |(x, y): Point, apart: f32| {
            placed
                .iter()
                .all(|((ox, oy), other)| (x - ox).hypot(y - oy) >= radius + other + apart)
        };
        let goes = || {
            let (x, y) = stood[at].unwrap_or_default();
            let mut far = 0.;
            loop {
                let mut around = (0..32).map(|turn| {
                    let turn = turn as f32 / 32. * std::f32::consts::TAU;
                    (x + far * WIDE * turn.cos(), y + far * turn.sin())
                });
                if let Some(place) = around.find(|place| is_free(*place, apart)) {
                    return place;
                }
                far += (radius * 0.35).max(14.);
            }
        };
        let stays = stood[at].filter(|place| is_free(*place, 0.));
        let place = stays.unwrap_or_else(goes);
        placed.push((place, radius));
        out[at] = place;
    }
    out
}

/// Around where each group keeps, and about how far from there it reaches: those with the most links in the middle,
/// but around any that `stood` somewhere already, of which one that is `looked_at` goes for no other.
fn centers(
    dots: &[(usize, f32)],
    joined: &[usize],
    weights: &[f32],
    (stood, looked_at): (&[Option<Point>], Option<usize>),
) -> Vec<(Point, f32)> {
    let groups = stood.len();
    let (mut weight, mut links) = (vec![0_f32; groups], vec![0; groups]);
    for (at, (group, _)) in dots.iter().enumerate() {
        weight[*group] += weights[at];
        links[*group] += joined[at];
    }
    let radii: Vec<f32> = weight.into_iter().map(reach_of).collect();
    let mut order: Vec<usize> = (0..groups).collect();
    let larger = |a: usize, b: usize| radii[b].total_cmp(&radii[a]);
    order.sort_by(|a, b| {
        let stands = |at: usize| (Some(at) == looked_at, stood[at].is_some());
        let more = stands(*b).cmp(&stands(*a));
        let more = more.then(links[*b].cmp(&links[*a]));
        more.then(larger(*a, *b)).then(a.cmp(b))
    });
    let at_first = packed(&radii, &order, stood, BETWEEN[0]);
    // How large all of them can be shown says how much room a name takes.
    let far = |along: fn(&Point) -> f32| {
        let ends = at_first.iter().zip(&radii);
        let ends = ends.map(|(at, radius)| [along(at) - radius, along(at) + radius]);
        let ends: Vec<[f32; 2]> = ends.collect();
        let least = ends.iter().map(|own| own[0]).fold(f32::MAX, f32::min);
        ends.iter().map(|own| own[1]).fold(f32::MIN, f32::max) - least
    };
    let [wide, high, most] = SHOWN;
    let shown = (wide / far(|at| at.0)).min(high / far(|at| at.1)).min(most);
    let apart = BETWEEN[0] + BETWEEN[1] / shown.max(0.05);
    packed(&radii, &order, stood, apart)
        .into_iter()
        .zip(radii)
        .collect()
}

/// What a web was before its files changed: the place among its dots each had that was there, which of its groups each of
/// now is, and which of them is looked at.
#[derive(Clone, Copy)]
pub struct Before<'a> {
    pub web: &'a Forces,
    pub was: &'a [Option<usize>],
    pub groups: &'a [Option<usize>],
    pub looked_at: Option<usize>,
}

impl Forces {
    /// The dots of these groups and radii, each around its group.
    pub fn new(dots: &[(usize, f32)], links: Vec<(usize, usize)>) -> Self {
        Self::made(dots, links, None)
    }

    /// What a web of `before` comes to with these dots. All of its own stay about where they were, and only those of a
    /// group move for which something came or grew.
    pub fn after(before: Before, dots: &[(usize, f32)], links: Vec<(usize, usize)>) -> Self {
        Self::made(dots, links, Some(before))
    }

    fn made(dots: &[(usize, f32)], links: Vec<(usize, usize)>, before: Option<Before>) -> Self {
        let groups = dots.iter().map(|(group, _)| group + 1).max().unwrap_or(0);
        let mut joined = vec![0; dots.len()];
        for (from, to) in &links {
            joined[*from] += 1;
            joined[*to] += 1;
        }
        let mut loose = vec![0_f32; groups];
        for ((group, _), joined) in dots.iter().zip(&joined) {
            loose[*group] += if *joined > 0 { 0. } else { 1. };
        }
        let weight = |(at, (group, _)): (usize, &(usize, f32))| match joined[at] {
            0 => (SOME / loose[*group]).powf(0.45).clamp(LOOSE, 1.),
            _ => 1.,
        };
        let weights: Vec<f32> = dots.iter().enumerate().map(weight).collect();
        let was = |group: usize| before.and_then(|own| own.groups.get(group).copied()?);
        let stood = |group: usize| Some(before?.web.centers[was(group)?].0);
        let stood: Vec<Option<Point>> = (0..groups).map(stood).collect();
        let looked_at = before.and_then(|own| own.looked_at);
        let looked_at = looked_at.and_then(|own| (0..groups).find(|at| was(*at) == Some(own)));
        let centers = centers(dots, &joined, &weights, (&stood, looked_at));
        // How warm it gets for what is another of each group.
        let mut warms = vec![if before.is_some() { 0. } else { 1_f32 }; groups];
        let mut warms_for = |group: usize, by: f32| warms[group] = warms[group].max(by);
        // Those that are joined to most begin in the middle, each a golden angle further around.
        let mut order: Vec<usize> = (0..dots.len()).collect();
        order.sort_by_key(|at| (std::cmp::Reverse(joined[*at]), *at));
        let mut nth = vec![0; groups];
        let mut all = vec![Dot::default(); dots.len()];
        for at in order {
            let (group, radius) = dots[at];
            let count = nth[group] as f32;
            nth[group] += 1;
            let ((x, y), _) = centers[group];
            let (far, turn) = (11. * (count + 0.5).sqrt(), count * 2.399_963);
            let was = before.and_then(|own| own.web.dots.get(own.was[at]?));
            match was {
                None => warms_for(group, HELD),
                Some(was) if radius > was.radius => warms_for(group, GREW),
                Some(_) => {}
            }
            let begins = (x + far * turn.cos(), y + far * turn.sin());
            all[at] = Dot {
                at: was.map_or(begins, |was| was.at),
                speed: (0., 0.),
                radius,
                group,
            };
        }
        if let Some(Before { web, was, .. }) = before {
            for (group, (stood, (place, _))) in stood.iter().zip(&centers).enumerate() {
                if stood.is_some_and(|stood| stood != *place) {
                    warms_for(group, HELD);
                }
            }
            // Two that lead to one another by now come together.
            let joined: HashSet<(usize, usize)> = web.links.iter().copied().collect();
            for (from, to) in &links {
                if let (Some(a), Some(b)) = (was[*from], was[*to])
                    && !joined.contains(&(a.min(b), a.max(b)))
                {
                    warms_for(dots[*from].0, HELD);
                }
            }
        }
        Self {
            warm: warms.iter().copied().fold(0., f32::max),
            before: all.iter().map(|dot| dot.at).collect(),
            awake: warms.iter().map(|warm| *warm > 0.).collect(),
            dots: all,
            links,
            joined,
            weights,
            centers,
            held: None,
            idle: 0,
            steady: 0,
        }
    }

    /// Nothing moves: it cooled down, or all of it stands around the dot that is held.
    pub fn rests(&self) -> bool {
        self.steady >= STEADY || self.warm < RESTS && (self.held.is_none() || self.idle >= IDLE)
    }

    /// Whether the dots of the group `group` move.
    pub fn moves(&self, group: usize) -> bool {
        !self.rests() && self.awake[group]
    }

    /// Goes on until it rests.
    pub fn settles(&mut self) {
        for _ in 0..STEPS {
            if self.rests() {
                return;
            }
            self.steps();
        }
        self.warm = 0.;
    }

    /// Takes the dot `dot` to `at`, and those of its group with it.
    pub fn holds(&mut self, dot: usize, at: Point) {
        let Some(own) = self.dots.get(dot).copied() else {
            return;
        };
        if self.rests() && self.held.is_none() {
            self.awake.fill(false);
        }
        self.awake[own.group] = true;
        if self.held != Some((dot, at)) {
            (self.idle, self.steady) = (0, 0);
        }
        self.held = Some((dot, at));
        // It is where the pointer is at once, and no step later.
        (self.dots[dot].at, self.dots[dot].speed) = (at, (0., 0.));
        self.before[dot] = at;
    }

    /// The dot that was held goes back, as warm as if it had been held for long, or one that was only put down on another
    /// would stay there.
    pub fn lets_go(&mut self) {
        if let Some((dot, _)) = self.held.take() {
            self.awake[self.dots[dot].group] = true;
            (self.warm, self.steady) = (HELD, 0);
        }
    }

    /// Has all of it rest where it is.
    #[cfg(test)]
    pub fn rests_here(&mut self) {
        (self.warm, self.steady) = (0., STEADY);
    }

    /// Has a dot be another size, for which those around it make room.
    pub fn grows(&mut self, dot: usize, radius: f32) {
        let Some(own) = self.dots.get_mut(dot).filter(|own| own.radius != radius) else {
            return;
        };
        let is_larger = radius > own.radius;
        own.radius = radius;
        if is_larger {
            let group = own.group;
            if self.rests() && self.held.is_none() {
                self.awake.fill(false);
            }
            (self.awake[group], self.steady) = (true, 0);
            self.warm = self.warm.max(GREW);
        }
    }

    /// Goes on from where `other` has the dot `from` as its own dot `to`, and from how warm that was.
    pub fn takes(&mut self, to: usize, other: &Self, from: usize) {
        let was = other.dots[from];
        (self.dots[to].at, self.dots[to].speed) = (was.at, was.speed);
        self.before[to] = other.before[from];
        if other.moves(was.group) {
            self.awake[self.dots[to].group] = true;
            self.warm = self.warm.max(other.warm);
        }
    }

    /// The dots so far on the way to where the last step took them, from 0 to 1.
    pub fn shown(&self, along: f32) -> Vec<Dot> {
        let dots = self.dots.iter().zip(&self.before);
        let dots = dots.map(|(dot, before)| {
            let on = |from: f32, to: f32| from + (to - from) * along;
            Dot {
                at: (on(before.0, dot.at.0), on(before.1, dot.at.1)),
                ..*dot
            }
        });
        dots.collect()
    }

    /// One step on: a 60th of a second.
    pub fn steps(&mut self) {
        self.goes();
        let went = self.dots.iter().zip(&self.before);
        let went = went.map(|(dot, was)| (dot.at.0 - was.0).abs().max((dot.at.1 - was.1).abs()));
        let is_still = went.fold(0., f32::max) < STILL;
        self.steady = if is_still { self.steady + 1 } else { 0 };
    }

    fn goes(&mut self) {
        for (before, dot) in self.before.iter_mut().zip(&self.dots) {
            *before = dot.at;
        }
        self.idle = self.idle.saturating_add(1);
        let (to, by) = match (self.held.is_some(), self.idle < IDLE) {
            (true, true) if self.warm < HELD => (HELD, 0.12),
            (true, true) => (HELD, COOLS),
            (true, false) => (0., SOON),
            (false, _) => (0., COOLS),
        };
        self.warm += (to - self.warm) * by;
        let warm = self.warm;
        for (from, to) in &self.links {
            let (a, b) = (self.dots[*from], self.dots[*to]);
            if !self.awake[a.group] {
                continue;
            }
            let (x, y) = (
                b.at.0 + b.speed.0 - a.at.0 - a.speed.0,
                b.at.1 + b.speed.1 - a.at.1 - a.speed.1,
            );
            let far = x.hypot(y).max(1e-3);
            let (own, other) = (self.joined[*from] as f32, self.joined[*to] as f32);
            let wants = APART + a.radius + b.radius;
            let pull = (far - wants) / far * warm / own.min(other).max(1.);
            // The one joined to more gives way less.
            let share = own / (own + other).max(1.);
            let (x, y) = (x * pull, y * pull);
            let to = &mut self.dots[*to].speed;
            *to = (to.0 - x * share, to.1 - y * share);
            let from = &mut self.dots[*from].speed;
            *from = (from.0 + x * (1. - share), from.1 + y * (1. - share));
        }
        self.pushes(warm);
        for dot in self.dots.iter_mut().filter(|dot| self.awake[dot.group]) {
            let ((x, y), _) = self.centers[dot.group];
            dot.speed.0 += (x - dot.at.0) * HOLDS * warm;
            dot.speed.1 += (y - dot.at.1) * HOLDS * warm * 1.15;
        }
        for (at, dot) in self.dots.iter_mut().enumerate() {
            if !self.awake[dot.group] {
                continue;
            }
            if let Some((_, place)) = self.held.filter(|(held, _)| *held == at) {
                (dot.at, dot.speed) = (place, (0., 0.));
                continue;
            }
            dot.speed = (dot.speed.0 * KEEPS, dot.speed.1 * KEEPS);
            dot.at = (dot.at.0 + dot.speed.0, dot.at.1 + dot.speed.1);
        }
    }

    /// Each pushes away what is near it: only those are looked at, however many there are. What rests is not moved by that,
    /// and pushes as any other: nothing comes to lie on it.
    fn pushes(&mut self, warm: f32) {
        let cell = |at: Point| ((at.0 / REACH).floor() as i32, (at.1 / REACH).floor() as i32);
        let mut cells: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (at, dot) in self.dots.iter().enumerate() {
            cells.entry(cell(dot.at)).or_default().push(at);
        }
        let mut pushed = vec![(0_f32, 0_f32); self.dots.len()];
        let awake = self.dots.iter().enumerate();
        for (at, dot) in awake.filter(|(_, dot)| self.awake[dot.group]) {
            let (cx, cy) = cell(dot.at);
            for x in cx - 1..=cx + 1 {
                for y in cy - 1..=cy + 1 {
                    for other in cells.get(&(x, y)).into_iter().flatten() {
                        let to = &self.dots[*other];
                        let moves = self.awake[to.group];
                        // Each pair of those that move once.
                        if *other == at || moves && *other < at {
                            continue;
                        }
                        let (mut dx, mut dy) = (to.at.0 - dot.at.0, to.at.1 - dot.at.1);
                        if dx == 0. && dy == 0. {
                            // Two at one place go apart all the same, and always the same way.
                            (dx, dy) = (0.1 + (at % 7) as f32 * 0.01, 0.1);
                        }
                        let far = dx.hypot(dy);
                        if far > REACH {
                            continue;
                        }
                        let pushes = PUSHES * (self.weights[at] * self.weights[*other]).sqrt();
                        // It ends where it is felt no more, rather than at once, by which two would go to and fro there.
                        let fades = 1. - (far / REACH).powi(2);
                        let mut by = pushes * warm * fades / (far * far).max(24.);
                        let near = dot.radius + to.radius + ROOM - far;
                        if near > 0. {
                            by += near / far * 0.35;
                        }
                        pushed[at].0 -= dx * by;
                        pushed[at].1 -= dy * by;
                        if moves {
                            pushed[*other].0 += dx * by;
                            pushed[*other].1 += dy * by;
                        }
                    }
                }
            }
        }
        for (dot, by) in self.dots.iter_mut().zip(pushed) {
            dot.speed = (dot.speed.0 + by.0, dot.speed.1 + by.1);
        }
    }
}

/// From where to where some dots lie, with their own size.
pub fn around<'a>(dots: impl IntoIterator<Item = &'a Dot>) -> Option<[f32; 4]> {
    dots.into_iter().fold(None, |all: Option<[f32; 4]>, dot| {
        let ((x, y), r) = (dot.at, dot.radius);
        let own = [x - r, y - r, x + r, y + r];
        Some(match all {
            None => own,
            Some(all) => [
                all[0].min(own[0]),
                all[1].min(own[1]),
                all[2].max(own[2]),
                all[3].max(own[3]),
            ],
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A web of `count` dots of a group, each joined to the one before it.
    fn chain(count: usize) -> Forces {
        let links = (1..count).map(|at| (at - 1, at)).collect();
        let mut own = Forces::new(&vec![(0, 4.); count], links);
        own.settles();
        own
    }

    /// What `web` comes to, of which nothing is looked at, and each group is what its first dot was of.
    fn after(
        web: &Forces,
        was: &[Option<usize>],
        dots: &[(usize, f32)],
        links: Vec<(usize, usize)>,
    ) -> Forces {
        let of = |group: usize| {
            let mut own = dots.iter().zip(was).filter(|((own, _), _)| *own == group);
            own.find_map(|(_, was)| Some(web.dots[(*was)?].group))
        };
        let count = dots.iter().map(|(group, _)| group + 1).max().unwrap_or(0);
        let groups: Vec<Option<usize>> = (0..count).map(of).collect();
        let before = Before {
            web,
            was,
            groups: &groups,
            looked_at: None,
        };
        Forces::after(before, dots, links)
    }

    fn far(own: &Forces, a: usize, b: usize) -> f32 {
        let (a, b) = (own.dots[a].at, own.dots[b].at);
        (a.0 - b.0).hypot(a.1 - b.1)
    }

    #[test]
    fn it_comes_to_rest_with_what_is_joined_beside_one_another() {
        let own = chain(40);
        assert!(own.rests());
        let joined: f32 = own.links.iter().map(|(a, b)| far(&own, *a, *b)).sum();
        let joined = joined / own.links.len() as f32;
        let mut all = 0.;
        for a in 0..40 {
            for b in a + 1..40 {
                assert!(far(&own, a, b) > 7., "{a} lies on {b}");
                all += far(&own, a, b);
            }
        }
        assert!(joined * 1.8 < all / 780., "{joined} of {}", all / 780.);
        // It is the same web each time.
        assert_eq!(own.dots, chain(40).dots);
    }

    #[test]
    fn groups_lie_beside_one_another() {
        let dots: Vec<(usize, f32)> = (0..90)
            .map(|at| (usize::from(at >= 60) + usize::from(at >= 80), 4.))
            .collect();
        let mut own = Forces::new(&dots, vec![(0, 1), (61, 62), (81, 82)]);
        own.settles();
        let of = |group: usize| own.dots.iter().filter(move |dot| dot.group == group);
        let around = [0, 1, 2].map(|group| around(of(group)).unwrap());
        for (a, b) in [(0, 1), (0, 2), (1, 2)] {
            let (a, b) = (around[a], around[b]);
            let apart = a[2] < b[0] || b[2] < a[0] || a[3] < b[1] || b[3] < a[1];
            assert!(apart, "{around:?}");
        }
    }

    /// Many that are joined to none take less room than as many that are, and those with links stand in the middle.
    #[test]
    fn what_is_joined_to_none_keeps_close_together_and_aside() {
        let dots: Vec<(usize, f32)> = (0..460).map(|at| (usize::from(at >= 400), 4.)).collect();
        let links: Vec<(usize, usize)> = (401..460).map(|at| (at - 1, at)).collect();
        let mut own = Forces::new(&dots, links);
        own.settles();
        let of = |group: usize| own.dots.iter().filter(move |dot| dot.group == group);
        let [loose, joined] = [0, 1].map(|group| around(of(group)).unwrap());
        assert!(loose[2] - loose[0] < 480., "{loose:?}");
        let middle = |part: [f32; 4]| ((part[0] + part[2]) / 2.).hypot((part[1] + part[3]) / 2.);
        assert!(
            middle(joined) < 40. && middle(loose) > 200.,
            "{joined:?} {loose:?}"
        );
    }

    #[test]
    fn a_dot_that_is_taken_along_takes_its_own_with_it() {
        let mut own = chain(12);
        let (was, next) = (own.dots[6].at, own.dots[7].at);
        let to = (was.0 + 300., was.1);
        own.holds(6, to);
        assert!(!own.rests());
        (0..90).for_each(|_| own.steps());
        assert_eq!(own.dots[6].at, to);
        assert!(
            own.dots[7].at.0 > next.0 + 60.,
            "{:?} from {next:?}",
            own.dots[7].at
        );
        own.lets_go();
        own.settles();
        assert!(own.rests() && own.dots[6].at.0 < to.0 - 60.);
    }

    /// It is where it is held before any step is taken, and the others come there smoothly between two of them.
    #[test]
    fn a_dot_that_is_held_is_there_at_once_and_other_groups_stay() {
        let dots: Vec<(usize, f32)> = (0..30).map(|at| (at / 15, 4.)).collect();
        let links = (1..30).filter(|at| at % 15 > 0).map(|at| (at - 1, at));
        let mut own = Forces::new(&dots, links.collect());
        own.settles();
        let was = own.dots.clone();
        let to = (was[3].at.0 + 120., was[3].at.1 - 40.);
        own.holds(3, to);
        assert_eq!(own.shown(0.)[3].at, to);
        assert_eq!(own.shown(1.)[4].at, was[4].at);
        (0..20).for_each(|_| own.steps());
        let (from, now) = (own.shown(0.)[4].at, own.shown(1.)[4].at);
        assert!(now != from && now == own.dots[4].at);
        let half = own.shown(0.5)[4].at;
        assert!((half.0 - (from.0 + now.0) / 2.).abs() < 1e-3);
        let places = |own: &[Dot]| own.iter().map(|dot| dot.at).collect::<Vec<_>>();
        assert_eq!(
            places(&own.dots[15..]),
            places(&was[15..]),
            "the other rests"
        );
        // One of that is held before the first has come to rest: both move.
        own.lets_go();
        own.steps();
        own.holds(20, (was[20].at.0 + 90., was[20].at.1));
        let before = own.dots.clone();
        (0..8).for_each(|_| own.steps());
        assert!(own.dots[5].at != before[5].at && own.dots[21].at != before[21].at);
    }

    /// All about a dot rests three seconds after the pointer that holds it does: also where dots would go to and fro.
    #[test]
    fn it_rests_as_the_pointer_does() {
        for count in 3..24 {
            for (at, to) in [
                (1, (150., -60.)),
                (count / 2, (90., 200.)),
                (0, (-260., 10.)),
            ] {
                let mut own = chain(count);
                let from = own.dots[at].at;
                own.holds(at, (from.0 + to.0, from.1 + to.1));
                let steps = (0..180).find(|_| {
                    own.steps();
                    own.rests()
                });
                assert!(steps.is_some(), "{count} dots, {at} held");
                // Once the pointer goes on they come along again.
                let next = own.dots[(at + 1) % count].at;
                own.holds(at, (from.0 + 3. * to.0, from.1 + 3. * to.1));
                assert!(!own.rests());
                (0..60).for_each(|_| own.steps());
                assert_ne!(own.dots[(at + 1) % count].at, next);
            }
        }
    }

    /// What another group does meanwhile takes nothing from the one whose dot is held.
    #[test]
    fn a_dot_goes_back_though_another_project_changed_meanwhile() {
        let dots: Vec<(usize, f32)> = (0..16).map(|at| (at / 8, 4.)).collect();
        let links = (1..16).filter(|at| at % 8 > 0).map(|at| (at - 1, at));
        let mut own = Forces::new(&dots, links.collect());
        own.settles();
        let from = own.dots[3].at;
        let to = (from.0 + 140., from.1);
        own.holds(3, to);
        while !own.rests() {
            own.steps();
        }
        own.grows(12, 9.);
        own.lets_go();
        own.settles();
        assert!(own.dots[3].at.0 < to.0 - 60., "{:?}", own.dots[3].at);
    }

    #[test]
    fn what_was_there_stays_as_others_come() {
        let before = chain(20);
        let links: Vec<(usize, usize)> = (1..22).map(|at| (at - 1, at)).collect();
        let was = |count: usize| {
            (0..count)
                .map(|at| (at < 20).then_some(at))
                .collect::<Vec<_>>()
        };
        let mut own = after(&before, &was(22), &[(0, 4.); 22], links.clone());
        own.settles();
        let moved = (0..20).map(|at| {
            let (a, b) = (own.dots[at].at, before.dots[at].at);
            (a.0 - b.0).hypot(a.1 - b.1)
        });
        let most = moved.fold(0., f32::max);
        assert!(most < 60., "{most}");
        // Nothing moves where nothing changed.
        let same = after(&before, &was(20), &[(0, 4.); 20], links[..19].to_vec());
        assert!(same.rests());
        // One that is larger by now has the room for that, though another went with it.
        let mut dots = [(0, 4.); 19];
        (dots[3].1, dots[4].1) = (10., 10.);
        let mut own = after(&before, &was(19), &dots, links[..18].to_vec());
        assert!(!own.rests());
        own.settles();
        assert!(far(&own, 3, 4) > 20., "{}", far(&own, 3, 4));
        // Two that were far from one another come together once one leads to the other.
        let mut links = links[..19].to_vec();
        links.push((0, 19));
        let mut own = after(&before, &was(20), &[(0, 4.); 20], links);
        assert!(!own.rests());
        own.settles();
        assert!(far(&own, 0, 19) < far(&before, 0, 19) * 0.7);
        assert!(around(&Forces::new(&[], vec![]).dots).is_none());
    }

    /// Whoever looks at a project has it where it is, whatever becomes of the others: also of one that has the most
    /// links by now, which would stand in the middle in a web that is made anew.
    #[test]
    fn a_group_stays_where_it_is_as_another_changes() {
        let dots: Vec<(usize, f32)> = (0..45).map(|at| (at / 15, 4.)).collect();
        let links = |has_more: bool| -> Vec<(usize, usize)> {
            let own = (1..15).map(|at| (at - 1, at));
            let each = [1, 2].map(|by| (by..15).map(move |at| (30 + at - by, 30 + at)));
            let more = each.into_iter().flatten().filter(|_| has_more);
            own.chain(more).collect()
        };
        let mut before = Forces::new(&dots, links(false));
        before.settles();
        // The third has more links by now than the first, two dots more, and is told of first.
        let turned: Vec<usize> = (30..45).chain(0..30).collect();
        let mut was: Vec<Option<usize>> = turned.iter().map(|at| Some(*at)).collect();
        let mut now: Vec<(usize, f32)> = (0..45).map(|at| (at / 15, 4.)).collect();
        for _ in 0..2 {
            was.push(None);
            now.push((0, 4.));
        }
        let of = |links: Vec<(usize, usize)>| -> Vec<(usize, usize)> {
            let at = |was: usize| turned.iter().position(|own| *own == was).unwrap();
            let own = links
                .into_iter()
                .map(|(a, b)| (at(a).min(at(b)), at(a).max(at(b))));
            own.collect()
        };
        let anew = Forces::new(&now, of(links(true)));
        assert_ne!(anew.centers[1].0, before.centers[0].0);
        let mut own = after(&before, &was, &now, of(links(true)));
        for (group, was) in [(0, 2), (1, 0), (2, 1)] {
            assert_eq!(own.centers[group].0, before.centers[was].0);
        }
        assert!(own.moves(0) && !own.moves(1) && !own.moves(2));
        own.settles();
        for (at, was) in turned.iter().enumerate().skip(15) {
            assert_eq!(own.dots[at].at, before.dots[*was].at);
        }
        // What a group was on its way to goes on in the next web.
        before.grows(3, 9.);
        assert!(before.moves(0));
        let mut own = after(&before, &was, &now, of(links(false)));
        for (to, from) in was
            .iter()
            .enumerate()
            .filter_map(|(to, from)| Some((to, (*from)?)))
        {
            own.takes(to, &before, from);
        }
        assert!(own.moves(0) && own.moves(1) && !own.moves(2));
    }

    /// One that was taken far from its place rests where it came to on the way back. What comes later may have its place
    /// there, and lies beside it all the same.
    #[test]
    fn nothing_comes_to_lie_on_what_rests() {
        let mut nearest = f32::MAX;
        for turn in 0..16 {
            for far in (40..900).step_by(20) {
                let (far, turn) = (far as f32, turn as f32 / 16. * std::f32::consts::TAU);
                let mut before = Forces::new(&[(0, 4.)], vec![]);
                before.settles();
                before.holds(0, (far * turn.cos(), far * turn.sin()));
                before.lets_go();
                before.settles();
                let rests = before.dots[0].at;
                let dots = [(0, 4.), (1, 4.)];
                let mut own = after(&before, &[Some(0), None], &dots, vec![]);
                let (x, y) = own.centers[1].0;
                nearest = nearest.min((x - rests.0).hypot(y - rests.1));
                own.settles();
                assert_eq!(own.dots[0].at, rests);
                let near = self::far(&own, 0, 1);
                assert!(near > 11., "{near} after {far} at {turn}");
            }
        }
        // Some of them have their place right there.
        assert!(nearest < 8., "{nearest}");
    }

    /// A project whose only memory is called otherwise by now is the same project.
    #[test]
    fn a_group_may_have_no_dot_of_before() {
        let dots: Vec<(usize, f32)> = (0..18).map(|at| (at, 4.)).collect();
        let mut web = Forces::new(&dots, vec![]);
        web.settles();
        let was: Vec<Option<usize>> = (0..18).map(|at| (at != 4).then_some(at)).collect();
        let groups: Vec<Option<usize>> = (0..18).map(Some).collect();
        let before = Before {
            web: &web,
            was: &was,
            groups: &groups,
            looked_at: Some(4),
        };
        let mut own = Forces::after(before, &dots, vec![]);
        assert_eq!(own.centers, web.centers);
        own.settles();
        let off = (own.dots[4].at.0 - web.dots[4].at.0).hypot(own.dots[4].at.1 - web.dots[4].at.1);
        assert!(off < 12., "{off}");
    }

    /// Where one outgrew the room it had one of the two goes aside, no further than it has to: whichever has fewer links,
    /// or is not looked at.
    #[test]
    fn a_group_goes_aside_for_one_that_outgrew_its_room() {
        let dots: Vec<(usize, f32)> = (0..30).map(|at| (usize::from(at >= 20), 4.)).collect();
        let links: Vec<(usize, usize)> = (1..20).map(|at| (at - 1, at)).collect();
        let mut before = Forces::new(&dots, links.clone());
        before.settles();
        let many = 400;
        let mut now = dots.clone();
        now.extend(vec![(0, 4.); many]);
        let was: Vec<Option<usize>> = (0..30).map(Some).chain(vec![None; many]).collect();
        for (looked_at, goes) in [(None, 1), (Some(0), 1), (Some(1), 0)] {
            let before = Before {
                web: &before,
                was: &was,
                groups: &[Some(0), Some(1)],
                looked_at,
            };
            let mut own = Forces::after(before, &now, links.clone());
            let stays = 1 - goes;
            assert_eq!(own.centers[stays].0, before.web.centers[stays].0);
            assert_ne!(own.centers[goes].0, before.web.centers[goes].0);
            // The larger one has much that came, and the other goes only where it has to.
            assert_eq!((own.moves(0), own.moves(1)), (true, goes == 1));
            own.settles();
            let [((ax, ay), a), ((bx, by), b)] = [own.centers[0], own.centers[1]];
            let far = (ax - bx).hypot(ay - by);
            assert!(far >= a + b && far < 2.5 * (a + b), "{far} for {a} and {b}");
            let of = |group: usize| own.dots.iter().filter(move |dot| dot.group == group);
            let [left, top, right, foot] = around(of(1)).unwrap();
            let off = ((left + right) / 2. - bx).hypot((top + foot) / 2. - by);
            assert!(off < b, "{off} from the middle of {b}");
        }
    }
}
