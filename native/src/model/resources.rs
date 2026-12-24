//! What this computer's CPU, memory and GPU do, and how much of it is Agent Studio's
//! (src-tauri/core/src/resources.rs). The app reads the computer only as it is asked: every two
//! seconds while something shows it, never otherwise, and who uses what only while that is shown.
//! Nothing of it is kept.
use super::read::each;
use crate::{client::Client, format::Millis};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Task};
use serde::Deserialize;
use serde_json::json;
use std::{cell::Cell, rc::Rc, time::Duration};

/// How often what is shown is asked for. The app reads its computer about as often at most.
const EVERY: Duration = Duration::from_secs(2);
/// How far back the totals go, the span of the charts.
pub const SPAN: Millis = 10 * 60_000;

/// All of something in use, and Agent Studio's part of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct Split {
    pub total: f64,
    pub studio: f64,
}

/// In bytes: all there is, what is in use, and Agent Studio's part of that.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct Memory {
    pub total: f64,
    pub used: f64,
    pub studio: f64,
}

/// A reading's totals, as the app writes them in a row: when, then the CPU in percent, the memory in
/// bytes and the GPU in percent, each with Agent Studio's part.
type Written = (Millis, f64, f64, f64, f64, Option<f64>, Option<f64>);

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(from = "Written")]
pub struct Point {
    pub at: Millis,
    pub cpu: Split,
    pub memory: Split,
    /// None where the GPU was not read.
    pub gpu: Option<Split>,
}

impl From<Written> for Point {
    fn from((at, cpu, own_cpu, memory, own_memory, gpu, own_gpu): Written) -> Self {
        let split = |total, studio| Split { total, studio };
        Self {
            at,
            cpu: split(cpu, own_cpu),
            memory: split(memory, own_memory),
            gpu: gpu.map(|gpu| split(gpu, own_gpu.unwrap_or(0.))),
        }
    }
}

/// Whose a process is, as reservations tell it (`machine::owner_key`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Owner {
    /// Agent Studio itself.
    App,
    /// A chat's, a workflow's or a screen's command, or a merge train, by the id it goes by.
    Chat(SharedString),
    /// A session of Claude Code or Codex outside Agent Studio.
    Session(SharedString),
    System,
    Wsl,
    #[serde(other)]
    User,
}

/// What something uses: shares in percent, memory in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Use {
    pub cpu: f64,
    pub memory: f64,
    #[serde(default)]
    pub gpu: Option<f64>,
    #[serde(default)]
    pub gpu_memory: Option<f64>,
}

/// What someone uses, and with which programs.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnerUse {
    pub owner: Owner,
    /// It is a part of Agent Studio.
    pub studio: bool,
    pub processes: usize,
    #[serde(flatten)]
    pub uses: Use,
    /// The part of its CPU that processes used which ended between two readings.
    #[serde(default)]
    pub ended: f64,
    #[serde(default, deserialize_with = "each")]
    pub programs: Vec<Program>,
}

/// A program's processes, together.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    pub name: SharedString,
    /// The WSL distribution they run in, where they do.
    #[serde(default)]
    pub distribution: Option<SharedString>,
    pub processes: usize,
    #[serde(flatten)]
    pub uses: Use,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Adapter {
    pub name: SharedString,
    /// In percent of its busiest engine's time.
    pub utilization: f64,
    pub studio: f64,
    #[serde(default, deserialize_with = "each")]
    pub engines: Vec<Engine>,
    #[serde(default)]
    pub memory_used: Option<f64>,
    #[serde(default)]
    pub memory_total: Option<f64>,
    #[serde(default)]
    pub studio_memory: f64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Engine {
    pub kind: SharedString,
    pub utilization: f64,
}

/// Who uses the computer, and its GPUs.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Details {
    #[serde(default, deserialize_with = "each")]
    pub owners: Vec<OwnerUse>,
    #[serde(default, deserialize_with = "each")]
    pub adapters: Vec<Adapter>,
}

/// A reading of the computer.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Usage {
    pub at: Millis,
    /// In percent.
    pub cpu: Split,
    pub memory: Memory,
    /// In percent, where the GPU can be read.
    #[serde(default)]
    pub gpu: Option<Split>,
    #[serde(default)]
    history: Option<Vec<Point>>,
    #[serde(default)]
    pub details: Option<Details>,
}

impl Usage {
    /// A reading of these alone, for pictures of what shows it.
    #[cfg(any(feature = "pictures", feature = "checks"))]
    pub fn of(cpu: Split, memory: Memory, gpu: Split) -> Self {
        Self {
            at: 0,
            cpu,
            memory,
            gpu: Some(gpu),
            history: None,
            details: None,
        }
    }

    fn point(&self) -> Point {
        Point {
            at: self.at,
            cpu: self.cpu,
            memory: Split {
                total: self.memory.used,
                studio: self.memory.studio,
            },
            gpu: self.gpu,
        }
    }
}

/// Adds a newer reading, and lets go of what is older than the charts' span. One told again, as an
/// ask soon after the last is, changes nothing.
fn add(history: &mut Vec<Point>, next: Point) {
    if history.last().is_some_and(|last| last.at >= next.at) {
        return;
    }
    history.retain(|point| point.at >= next.at - SPAN);
    history.push(next);
}

pub struct Resources {
    client: Client,
    current: Option<Rc<Usage>>,
    history: Rc<Vec<Point>>,
    /// The app is asked for the totals it kept until it answered once.
    wants_history: bool,
    /// How many show who uses what.
    detailed: usize,
    /// Something drew it since it was last asked for.
    drawn: Cell<bool>,
    asking: bool,
    /// Asked for again while it was being asked for.
    again: bool,
    asks: Option<Task<()>>,
}

impl Resources {
    pub fn new(client: &Client, cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self {
            client: client.clone(),
            current: None,
            history: Rc::default(),
            wants_history: true,
            detailed: 0,
            drawn: Cell::new(false),
            asking: false,
            again: false,
            asks: None,
        })
    }

    /// The latest reading, for what is being drawn: it is read again while that is on screen, and
    /// at once as it comes back there.
    pub fn read(resources: &Entity<Self>, cx: &mut App) -> Option<Rc<Usage>> {
        let state = resources.read(cx);
        state.drawn.set(true);
        let current = state.current.clone();
        if state.asks.is_none() {
            resources.update(cx, |this, cx| this.ask(cx));
        }
        current
    }

    /// The totals of the last ten minutes, oldest first.
    pub fn history(&self) -> &Rc<Vec<Point>> {
        &self.history
    }

    /// Who uses what is read as well from now on, at once and until `hides_details`.
    pub fn shows_details(&mut self, cx: &mut Context<Self>) {
        self.detailed += 1;
        self.ask(cx);
    }

    pub fn hides_details(&mut self) {
        self.detailed = self.detailed.saturating_sub(1);
    }

    /// Asks the app, one ask at a time.
    fn ask(&mut self, cx: &mut Context<Self>) {
        if self.asking {
            self.again = true;
            return;
        }
        self.asking = true;
        let wanted = json!({ "history": self.wants_history, "details": self.detailed > 0 });
        let answer = self.client.call::<Option<Usage>>("resource_usage", wanted);
        let next = cx.background_executor().timer(EVERY);
        self.asks = Some(cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let again = this.update(cx, |this: &mut Self, cx| this.take(answer, cx));
            if !again.unwrap_or(false) {
                next.await;
            }
            let _ = this.update(cx, |this, cx| this.go_on(cx));
        }));
    }

    /// Answers whether it was asked for again meanwhile.
    fn take(&mut self, answer: Result<Option<Usage>, String>, cx: &mut Context<Self>) -> bool {
        self.asking = false;
        // Without an answer the last reading stands, and the next ask tries again.
        if let Ok(Some(mut usage)) = answer {
            self.wants_history = false;
            match usage.history.take() {
                Some(history) => self.history = Rc::new(history),
                None => add(Rc::make_mut(&mut self.history), usage.point()),
            }
            self.current = Some(Rc::new(usage));
        }
        // Whatever shows it is drawn again, which says that it still does.
        cx.notify();
        self.again
    }

    /// Asks once more while something shows it.
    fn go_on(&mut self, cx: &mut Context<Self>) {
        let drawn = self.drawn.replace(false);
        let again = std::mem::take(&mut self.again);
        if drawn || again {
            self.ask(cx);
        } else {
            self.asks = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HasModel, Model, staged::Staged};
    use gpui_kit::TestAppContext;
    use serde_json::Value;

    fn reading(at: Millis) -> Value {
        json!({
            "at": at, "cores": 32,
            "cpu": { "total": 23.4, "studio": 9.1 },
            "memory": { "total": 64e9, "used": 26e9, "studio": 4e9 },
        })
    }

    #[test]
    fn what_the_app_answers_is_read() {
        let mut answer = reading(1000);
        answer["gpu"] = json!({ "total": 60, "studio": 45 });
        answer["history"] = json!([[1000, 50, 37.5, 26e9, 2e9, null, null]]);
        answer["details"] = json!({
            "owners": [
                { "owner": { "chat": "chat-a" }, "studio": true, "processes": 2, "cpu": 30,
                    "memory": 1.5e9, "gpu": 40, "gpuMemory": 6e9, "ended": 15, "programs": [
                        { "name": "cargo.exe", "processes": 1, "cpu": 12.5, "memory": 1e9 },
                        { "name": "Ubuntu", "distribution": "Ubuntu", "processes": 12, "cpu": 25,
                            "memory": 2e9 },
                    ] },
                { "owner": "app", "studio": true, "processes": 2, "cpu": 7.5, "memory": 5e8,
                    "ended": 0, "programs": [] },
                { "owner": { "session": "codex" }, "studio": false, "processes": 1, "cpu": 1,
                    "memory": 1, "ended": 0, "programs": [] },
            ],
            "adapters": [{ "name": "GeForce", "utilization": 60, "studio": 45,
                "engines": [{ "kind": "3D", "utilization": 60 }], "memoryUsed": 9e9,
                "memoryTotal": 17e9, "studioMemory": 6e9 }],
        });
        let usage: Usage = serde_json::from_value(answer).unwrap();
        let details = usage.details.as_ref().unwrap();
        let owners: Vec<&Owner> = details.owners.iter().map(|owner| &owner.owner).collect();
        let chat = Owner::Chat("chat-a".into());
        assert_eq!(
            owners,
            [&chat, &Owner::App, &Owner::Session("codex".into())]
        );
        let first = &details.owners[0];
        assert_eq!((first.uses.cpu, first.uses.gpu_memory), (30., Some(6e9)));
        assert_eq!(first.programs[1].distribution.as_deref(), Some("Ubuntu"));
        assert_eq!(details.adapters[0].memory_total, Some(17e9));
        assert_eq!(usage.history.unwrap()[0].gpu, None);
    }

    #[test]
    fn ten_minutes_of_readings_are_kept_each_once() {
        let at = |seconds: Millis| Point {
            at: seconds * 1000,
            cpu: Split::default(),
            memory: Split::default(),
            gpu: None,
        };
        let mut history = Vec::new();
        for seconds in [1, 3, 3, 3 + SPAN / 1000] {
            add(&mut history, at(seconds));
        }
        let kept: Vec<Millis> = history.iter().map(|point| point.at / 1000).collect();
        assert_eq!(kept, [3, 3 + SPAN / 1000]);
    }

    /// The app, what reads the computer in it, and what it was asked for each time.
    fn stage(cx: &mut TestAppContext) -> (Staged, Entity<Resources>) {
        let staged = cx.update(|cx| Model::stage(json!({ "conversations": [] }), 0, cx));
        let resources = cx.update(|cx| cx.model().resources.clone());
        (staged, resources)
    }

    fn asked(staged: &Staged) -> Vec<(bool, bool)> {
        let asked = staged.asked("resource_usage").into_iter();
        let flag = |asked: &Value, name: &str| asked[name].as_bool().unwrap();
        asked
            .map(|asked| (flag(&asked, "history"), flag(&asked, "details")))
            .collect()
    }

    fn pass(cx: &mut TestAppContext) {
        cx.executor().advance_clock(EVERY);
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn the_computer_is_read_only_while_something_shows_it(cx: &mut TestAppContext) {
        let (staged, resources) = stage(cx);
        pass(cx);
        assert!(asked(&staged).is_empty(), "nothing shows it");
        let draw = |cx: &mut TestAppContext| cx.update(|cx| Resources::read(&resources, cx));
        // An app that cannot read its computer answers nothing, and is asked for its totals again.
        staged.answers("resource_usage", |_| Ok(Value::Null));
        assert!(draw(cx).is_none());
        cx.run_until_parked();
        assert_eq!(asked(&staged), [(true, false)]);
        staged.answers("resource_usage", |asked| {
            let mut answer = reading(4000);
            if asked["history"] == true {
                answer["history"] = json!([[2000, 1, 1, 1, 1, null, null]]);
            }
            Ok(answer)
        });
        draw(cx);
        pass(cx);
        assert_eq!(draw(cx).unwrap().cpu.total, 23.4);
        let points = |cx: &mut TestAppContext| resources.read_with(cx, |r, _| r.history().len());
        assert_eq!(points(cx), 1);
        pass(cx);
        assert_eq!(
            asked(&staged),
            [(true, false), (true, false), (false, false)]
        );
        assert_eq!(points(cx), 2, "each reading joins the totals");
        // Nothing draws it any more.
        pass(cx);
        pass(cx);
        assert_eq!(asked(&staged).len(), 3);
        // Shown again, it is asked for at once.
        draw(cx);
        cx.run_until_parked();
        assert_eq!(asked(&staged).len(), 4);
    }

    #[gpui_kit::test]
    fn who_uses_what_is_read_while_that_is_shown(cx: &mut TestAppContext) {
        let (staged, resources) = stage(cx);
        staged.answers("resource_usage", |_| Ok(reading(4000)));
        cx.update(|cx| Resources::read(&resources, cx));
        // Opened before the first answer came, which the next ask follows.
        resources.update(cx, |resources, cx| resources.shows_details(cx));
        cx.run_until_parked();
        assert_eq!(asked(&staged), [(true, false), (false, true)]);
        // Opened between two asks, it is asked for at once.
        resources.update(cx, |resources, _| resources.hides_details());
        cx.update(|cx| Resources::read(&resources, cx));
        pass(cx);
        assert_eq!(asked(&staged).last(), Some(&(false, false)));
        resources.update(cx, |resources, cx| resources.shows_details(cx));
        cx.run_until_parked();
        assert_eq!(asked(&staged).last(), Some(&(false, true)));
        resources.update(cx, |resources, _| resources.hides_details());
    }
}
