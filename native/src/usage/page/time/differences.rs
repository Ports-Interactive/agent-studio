//! What made the difference from before: each cause by how much more or less it took, or how each model and each
//! project did. Where nothing was before, it is what the time went to. A press on a cause shows its color alone, and
//! one on a model or a project makes everything about it, as in Costs.
use super::{
    choices::{Choices, Figure, Group, List, Named, Per, cause_name},
    chooses,
    facts::{Facts, Project},
    picture::class,
    report::{Compared, Report, Row},
    words,
};
use crate::{
    kit::{Child, El, el, folder_icon, icon, many, print, tabs},
    ui::{ModelMark, made_of},
    usage::estimate::records::Cause,
};
use gpui_kit::SharedString;

/// How many models or projects show until all are asked for. Nine are no exception: as a tenth came, the ninth would go.
const FIRST: usize = 8;

type Change = Box<dyn Fn(&mut Choices)>;

/// A row as it stands in the list.
struct Line {
    key: SharedString,
    mark: Child,
    name: SharedString,
    /// What tells it from another of its name.
    more: Option<SharedString>,
    took: Compared,
    /// How many chats or replies it is told by, now and before.
    count: [usize; 2],
    /// The color of its bar.
    class: &'static str,
    /// What the pointer is told of it before what it took, and after that.
    hint: [Option<String>; 2],
    chosen: bool,
    press: Change,
}

/// So many of what the figure is of, or were.
fn counted<T>(report: &Report, row: &Row<T>) -> String {
    let asked = &report.asked;
    let (count, before) = match row.count {
        [0, was] => (was, " before"),
        [now, _] => (now, ""),
    };
    let count = match (asked.figure.is_of_one(), asked.per) {
        (true, Per::Chat) => many(count, "chat", "chats"),
        _ => many(count, "reply", "replies"),
    };
    format!("{count}{before}")
}

/// What each row of the list that shows is known by, in the order the report has them, and a number for what they are of:
/// of models and projects each is within the choice of the other alone, so a press on a row leaves its list as it stands.
pub fn keys(report: &Report, facts: &Facts, own: &Choices) -> (u64, Vec<SharedString>) {
    let side = report.side(report.lit(own.lit));
    let (list, mut asked) = (own.listed(), report.asked.clone());
    let keys = match list {
        List::Causes => {
            let causes = side.causes.iter();
            causes.map(|row| format!("{:?}", row.of).into()).collect()
        }
        List::Models => {
            asked.only.model = None;
            let models = side.models.iter();
            models
                .map(|row| facts.models[row.of].name.clone())
                .collect()
        }
        List::Projects => {
            asked.only.project = None;
            let projects = side.projects.iter();
            projects
                .map(|row| facts.projects[row.of].key.clone())
                .collect()
        }
    };
    (made_of((asked, own.lit, list)), keys)
}

fn causes(report: &Report, rows: &[Row<Cause>], own: &Choices) -> Vec<Line> {
    let line = |row: &Row<Cause>| {
        let (cause, group) = (row.of, Group::of(row.of));
        let chosen = own.alone() == Some(group);
        let count = counted(report, row);
        Line {
            key: format!("{cause:?}").into(),
            mark: el("i.tm-hue").class(class(group)).into(),
            name: cause_name(cause).into(),
            more: None,
            took: row.took,
            count: row.count,
            class: class(group),
            // All that waits has one color, and a press is on that.
            hint: [None, Some(format!("{count}\n{}", group.hint(chosen)))],
            chosen,
            press: Box::new(move |own| own.choose_group(group)),
        }
    };
    rows.iter().map(line).collect()
}

fn models(report: &Report, facts: &Facts, rows: &[Row<usize>], own: &Choices) -> Vec<Line> {
    let line = |row: &Row<usize>| {
        let model = facts.models[row.of].clone();
        let chosen = own.only.model.as_ref() == Some(&model);
        Line {
            key: model.name.clone(),
            mark: print(&ModelMark::of(model.provider, &model.name), 17., None).into(),
            name: model.name.clone(),
            more: None,
            took: row.took,
            count: row.count,
            class: class(Group::One),
            hint: [None, Some(counted(report, row))],
            chosen,
            press: Box::new(move |own| {
                own.only.model = (!chosen).then(|| model.clone());
            }),
        }
    };
    rows.iter().map(line).collect()
}

fn projects(
    report: &Report,
    (facts, icons): (&Facts, &[Option<SharedString>]),
    rows: &[Row<usize>],
    own: &Choices,
) -> Vec<Line> {
    let glyph = |at: usize, project: &Project| match project.location.has_folder() {
        true => folder_icon(icons.get(at).and_then(Option::as_ref), 16.),
        false => icon("message-circle", 16.),
    };
    let line = |row: &Row<usize>| {
        let project = &facts.projects[row.of];
        let named = Named {
            key: project.key.clone(),
            name: project.named(),
        };
        let chosen = own.only.project.as_ref();
        let chosen = chosen.is_some_and(|own| own.key == named.key);
        let path = project.location.has_folder();
        let path = path.then(|| project.location.path.to_string());
        Line {
            key: named.key.clone(),
            mark: glyph(row.of, project).into(),
            name: project.name.clone(),
            more: project.more.clone(),
            took: row.took,
            count: row.count,
            class: class(Group::One),
            hint: [path, Some(counted(report, row))],
            chosen,
            press: Box::new(move |own| own.only.project = (!chosen).then(|| named.clone())),
        }
    };
    rows.iter().map(line).collect()
}

/// A row: its difference from before, or where nothing was before, what it came to.
fn drawn(line: Line, most: f64, has_before: bool) -> El {
    let (took, change, name) = (words::known(line.took.now), line.took.change(), line.name);
    let (left, long) = match (has_before, change) {
        (true, Some(change)) => (change < 0., change.abs() / most * 50.),
        (true, None) => (false, 0.),
        (false, _) => (false, line.took.now.unwrap_or(0.) / most * 100.),
    };
    let from = match (has_before, left) {
        (false, _) => "left:0",
        (true, true) => "right:50%",
        (true, false) => "left:50%",
    };
    let bar = el("i.tm-hue").class(line.class);
    let bar = (long > 0.).then(|| bar.style(format!("{from};width:{long}%")));
    let (compared, says, now, last) = match has_before {
        true => {
            let told = |took: Option<f64>, count: usize| match took {
                Some(took) => words::brief(took),
                None if count == 0 => "none".into(),
                None => "not known".into(),
            };
            let [now, was] = line.count;
            let (now, was) = (told(line.took.now, now), told(line.took.was, was));
            let compared = format!("{now} now, {was} before");
            // A model or a project that took no part before has nothing to be longer than, and one that takes none now is
            // no shorter.
            let changed = match (change, line.count) {
                (Some(change), _) => words::signed(change),
                (None, [_, 0]) => "new".into(),
                (None, [0, _]) => "gone".into(),
                (None, _) => words::known(None),
            };
            let says = format!("{name}, {compared}, {changed}");
            (Some(compared), says, took, changed)
        }
        false => (None, format!("{name}, {took}"), String::new(), took),
    };
    let [first, count] = line.hint;
    let took = compared.into_iter().chain(count).collect::<Vec<_>>();
    let title = first.into_iter().chain([took.join(", ")]);
    let title = title.collect::<Vec<_>>().join("\n");
    let more = line.more.map(|more| el("small").child(more));
    let press = line.press;
    el("button.tm-row")
        .key(SharedString::from(format!("time/row/{}", line.key)))
        .class_if(line.chosen, "on")
        .pressed(line.chosen)
        .title(title)
        .says(says)
        .child(line.mark)
        .child(
            el("span.tm-name")
                .child(el("span").child(name))
                .children(more),
        )
        .child(
            el("span.tm-axis")
                .class_if(!has_before, "whole")
                .children(bar),
        )
        .child(el("small").child(now))
        .child(el("b").child(last))
        .press(move |_, _, cx| chooses(&*press, cx))
}

/// The differences below the picture: what is compared and how much it came to, then the rows of the list that shows.
/// `icons` are those of the projects by their places, and `order` is that in which the rows stand.
pub fn draw(
    report: &Report,
    (facts, icons): (&Facts, &[Option<SharedString>]),
    own: &Choices,
    order: &[usize],
) -> Vec<Child> {
    let lit = report.lit(own.lit);
    let side = report.side(lit);
    let list = own.listed();
    let lines = match list {
        List::Causes => causes(report, &side.causes, own),
        List::Models => models(report, facts, &side.models, own),
        List::Projects => projects(report, (facts, icons), &side.projects, own),
    };
    let mut lines: Vec<Option<Line>> = lines.into_iter().map(Some).collect();
    let stand = order.iter().filter_map(|at| lines.get_mut(*at)?.take());
    let mut lines: Vec<Line> = stand.collect();
    let took = side
        .took
        .of(own.alone().filter(|_| report.asked.figure.has_causes()));
    let name = match lit {
        Some(_) => el("button.chip")
            .key("time/lit")
            .title("Show all of it")
            .says(format!("Show all of it, not only {}", side.name))
            .child(el("span").child(side.name.clone()))
            .child(el("span").child("×"))
            .press(|_, _, cx| chooses(|own| own.lit = None, cx)),
        None => el("small.tm-of").child(side.name.clone()),
    };
    let total = took.change().map(|change| {
        let (now, was) = (words::known(took.now), words::known(took.was));
        el("b")
            .title(format!("{now} now, {was} before"))
            .child(words::signed(change))
    });
    let lists = List::of(report.asked.figure).iter();
    let lists = lists
        .map(|own| (*own, SharedString::from(own.name()), None))
        .collect();
    let choice = tabs("What by", &list, lists, |list, _, cx| {
        chooses(|own| (own.list, own.all) = (list, false), cx);
    });
    // The others of a list have theirs, also where the one that is chosen had nothing.
    let has_before = match lines.is_empty() {
        true => side.took.of(None).was.is_some(),
        false => lines.iter().any(|line| line.took.was.is_some()),
    };
    let head = match has_before {
        true => "What made the difference",
        false => "Where the time went",
    };
    let against = has_before.then(|| el("small").child(side.against.clone()));
    let head = el("div.tm-why")
        .child(el("h4").child(head))
        .child(name)
        .children(against)
        .children(total)
        .child(el("span.gap"))
        .child(choice.class("small"));
    let far = |line: &Line| match has_before {
        true => line.took.change().map(f64::abs),
        false => line.took.now,
    };
    let most = lines.iter().filter_map(far).fold(1., f64::max);
    let count = lines.len();
    let shown = if own.all { count } else { FIRST };
    lines.truncate(shown);
    let rows: Vec<El> = lines
        .into_iter()
        .map(|line| drawn(line, most, has_before))
        .collect();
    let none = rows.is_empty().then(|| {
        let what = match (report.asked.figure, report.asked.per) {
            (Figure::Average | Figure::Typical, Per::Chat) => "No chat ended then.",
            (Figure::Average | Figure::Typical, Per::Reply) => "No reply ended then.",
            (Figure::User | Figure::Computer, _) if took.now.is_none() => "Not recorded then.",
            (Figure::User, _) => "Nothing waited for you then.",
            (Figure::Computer, _) => "Nothing waited for the computer then.",
            (Figure::All, _) => "No reply then.",
        };
        el("p.none").child(what)
    });
    let all = own.all;
    let more = (count > FIRST).then(|| {
        el("button.quiet.ct-more")
            .key("time/more")
            .child(match all {
                true => "Show fewer".into(),
                false => format!("Show {} more", count - shown),
            })
            .press(move |_, _, cx| chooses(|own| own.all = !all, cx))
    });
    let rows = el("div.tm-rows")
        .children(rows)
        .children(none)
        .children(more);
    vec![head.into(), rows.into()]
}
