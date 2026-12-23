//! What this device keeps of the accounts' limits between two starts of the app: their last readings
//! (src/lib/usage-cache.ts), which the bars show while the accounts are read again, and the kinds
//! of limit each account showed (src/lib/shown-limits.ts), whose places its bars wait in. Kept under
//! 1.x's own names (`model.device`), never synced, and forgotten for accounts the workspace no
//! longer holds.
use super::limits::Slot;
use crate::model::{
    Provider,
    accounts::{UsageKey, UsageSnapshot},
    settings::Fleet,
};
use gpui_kit::SharedString;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub const READINGS: &str = "agent-studio.usage-readings";
pub const SHOWN: &str = "agent-studio.shown-limits";

/// The name 1.x keeps a reading by: its agent, the model it was read for and its connection.
fn name_of(key: &UsageKey) -> Option<String> {
    let connection = key.connection.as_ref()?;
    Some(format!("{}:{}:{connection}", key.provider.id(), key.model))
}

/// What a reading was read for, by its name and the reading itself; none where the two disagree.
fn key_of(name: &str, reading: &UsageSnapshot) -> Option<UsageKey> {
    let connection = reading.connection_id.clone()?;
    let model = name
        .strip_prefix(&*reading.provider)?
        .strip_prefix(':')?
        .strip_suffix(&*connection)?;
    Some(UsageKey {
        provider: Provider::of(&reading.provider)?,
        model: model.strip_suffix(':')?.to_owned().into(),
        connection: Some(connection),
    })
}

/// The readings kept in `saved`, of the connections `fleet` holds.
pub fn readings(saved: Option<&str>, fleet: &Fleet) -> Vec<(UsageKey, UsageSnapshot)> {
    let saved = saved.and_then(|saved| serde_json::from_str::<Value>(saved).ok());
    let saved = saved.filter(|saved| saved["version"] == 1);
    let held = saved
        .as_ref()
        .and_then(|saved| saved["readings"].as_object());
    let read = |(name, reading): (&String, &Value)| {
        if !reading["windows"].is_array() {
            return None;
        }
        let reading: UsageSnapshot = serde_json::from_value(reading.clone()).ok()?;
        let key = key_of(name, &reading)?;
        fleet.connection(key.connection.as_deref()?)?;
        Some((key, reading))
    };
    held.into_iter().flatten().filter_map(read).collect()
}

/// The readings to keep, as they are saved: what each account was read as, never what is known only
/// while its CLIs run, nor a reading made of what those told alone, which does not say which limits
/// the account has. None where there are none.
pub fn text<'a>(
    readings: impl Iterator<Item = (&'a UsageKey, &'a UsageSnapshot)>,
    fleet: &Fleet,
) -> Option<String> {
    let kept = readings.filter_map(|(key, reading)| {
        let name = name_of(key)?;
        let known = fleet.connection(key.connection.as_deref()?).is_some();
        let own = key_of(&name, reading).as_ref() == Some(key);
        if reading.partial || !known || !own {
            return None;
        }
        let mut saved = serde_json::to_value(UsageSnapshot {
            live: None,
            ..reading.clone()
        })
        .ok()?;
        let fields = saved.as_object_mut()?;
        fields.remove("kept");
        fields.remove("partial");
        Some((name, saved))
    });
    // In the order of their names, so that nothing new saves nothing.
    let kept: BTreeMap<String, Value> = kept.collect();
    (!kept.is_empty()).then(|| json!({ "version": 1, "readings": kept }).to_string())
}

/// The kinds of limit each account's bars showed after a reading of all its limits: a hint of where
/// they wait for the next one, and no reading.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown(BTreeMap<SharedString, (Provider, Vec<Slot>)>);

impl Shown {
    pub fn read(saved: Option<&str>) -> Self {
        let saved: Map<String, Value> = saved
            .and_then(|saved| serde_json::from_str(saved).ok())
            .unwrap_or_default();
        let entry = |(id, entry): (String, Value)| {
            let provider = Provider::of(entry["provider"].as_str()?)?;
            let limits = entry["limits"].as_array()?;
            let has = |slot: &Slot| limits.iter().any(|limit| limit == slot.id());
            let limits = Slot::ALL.into_iter().filter(has).collect();
            Some((id.into(), (provider, limits)))
        };
        Self(saved.into_iter().filter_map(entry).collect())
    }

    /// As it is kept.
    pub fn text(&self) -> String {
        let entries = self.0.iter().map(|(id, (provider, limits))| {
            let limits: Vec<&str> = limits.iter().map(|slot| slot.id()).collect();
            let entry = json!({ "provider": provider.id(), "limits": limits });
            (id.to_string(), entry)
        });
        Value::Object(entries.collect()).to_string()
    }

    /// The kinds of limit the bars of an account are expected to show: those they last showed here,
    /// else those of its agent's other accounts, else unknown.
    pub fn expected(&self, provider: Provider, connection: &str) -> Option<Vec<Slot>> {
        if let Some((own, limits)) = self.0.get(connection) {
            return (*own == provider).then(|| limits.clone());
        }
        let others = || self.0.values().filter(|(other, _)| *other == provider);
        others().next()?;
        let shows = |slot: &Slot| others().any(|(_, limits)| limits.contains(slot));
        Some(Slot::ALL.into_iter().filter(shows).collect())
    }

    /// Remembers what the bars of an account showed, and forgets the connections `fleet` no longer
    /// holds. Answers whether that changed anything.
    pub fn remember(
        &mut self,
        provider: Provider,
        connection: &SharedString,
        limits: Vec<Slot>,
        fleet: &Fleet,
    ) -> bool {
        let before = self.0.len();
        self.0
            .retain(|id, _| id == connection || fleet.connection(id).is_some());
        let forgot = self.0.len() != before;
        let shown = (provider, limits);
        let same = self.0.get(connection) == Some(&shown);
        if !same {
            self.0.insert(connection.clone(), shown);
        }
        forgot || !same
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::testing::{limit, reading};

    fn fleet(ids: &[&str]) -> Fleet {
        let connection = |id: &&str| json!({ "id": id, "accountId": "a", "environmentId": "e", "profile": "existing" });
        let connections: Vec<Value> = ids.iter().map(connection).collect();
        serde_json::from_value(json!({ "connections": connections })).unwrap()
    }

    fn of(connection: &str, used: f64) -> UsageSnapshot {
        let reset = json!(1_800_010_000);
        let hours = limit("five-hour", "5-hour", Some(used), reset, 300., None);
        UsageSnapshot {
            connection_id: Some(connection.to_owned().into()),
            credits: json!({ "kind": "claude", "enabled": true, "used": 12.5 }),
            ..reading(Provider::Claude, 1_800_000_000., vec![hours])
        }
    }

    fn key(provider: Provider, model: &str, connection: &str) -> UsageKey {
        UsageKey {
            provider,
            connection: Some(connection.to_owned().into()),
            model: model.to_owned().into(),
        }
    }

    #[test]
    fn readings_come_back_as_they_were_read() {
        let claude = Provider::Claude;
        let known = fleet(&["one", "two"]);
        let live = crate::model::live_usage::LiveAccount {
            plan_type: Some("max".into()),
            ..Default::default()
        };
        let read = UsageSnapshot {
            live: Some(live),
            kept: true,
            ..of("one", 40.)
        };
        let partial = UsageSnapshot {
            partial: true,
            ..of("two", 70.)
        };
        let readings_held = [
            (key(claude, "", "one"), read),
            (key(claude, "opus", "one"), of("one", 41.)),
            // Made of what its CLIs told alone, it does not say which limits the account has.
            (key(claude, "", "two"), partial),
            // Of a connection that is gone, or kept under another agent's name.
            (key(claude, "", "gone"), of("gone", 10.)),
            (key(Provider::Codex, "", "one"), of("one", 10.)),
        ];
        let held = || readings_held.iter().map(|(key, reading)| (key, reading));
        let kept = text(held(), &known).unwrap();
        assert!(!kept.contains("max") && !kept.contains("kept"));
        let back = readings(Some(&kept), &known);
        let expected = [
            (key(claude, "", "one"), of("one", 40.)),
            (key(claude, "opus", "one"), of("one", 41.)),
        ];
        assert_eq!(back, expected);
        let again = back.iter().map(|(key, reading)| (key, reading));
        assert_eq!(text(again, &known), Some(kept.clone()));
        assert!(readings(Some(&kept), &fleet(&["two"])).is_empty());
        assert_eq!(text(std::iter::empty(), &known), None);
    }

    #[test]
    fn what_cannot_be_read_is_left_out() {
        let known = fleet(&["one", "two"]);
        let reading = serde_json::to_value(of("one", 40.)).unwrap();
        let mut odd = reading.clone();
        odd["windows"] = json!("none");
        let saved = |version: u64| {
            let readings = json!({ "claude::one": odd, "claude::two": reading,
                "claude:sonnet:one": reading });
            json!({ "version": version, "readings": readings }).to_string()
        };
        let back = readings(Some(&saved(1)), &known);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].0, key(Provider::Claude, "sonnet", "one"));
        assert!(readings(Some(&saved(2)), &known).is_empty());
        assert!(readings(Some("{damaged"), &known).is_empty());
        assert!(readings(None, &known).is_empty());
    }

    #[test]
    fn an_account_expects_what_it_showed_or_its_agents_others_did() {
        use Slot::*;
        let (claude, codex) = (Provider::Claude, Provider::Codex);
        let known = fleet(&["one", "two", "three"]);
        let mut shown = Shown::default();
        assert_eq!(shown.expected(claude, "one"), None);
        assert!(shown.remember(claude, &"one".into(), vec![Weekly, FableWeekly], &known));
        assert!(!shown.remember(claude, &"one".into(), vec![Weekly, FableWeekly], &known));
        assert_eq!(
            shown.expected(claude, "one"),
            Some(vec![Weekly, FableWeekly])
        );
        assert_eq!(shown.expected(codex, "one"), None);
        assert_eq!(
            shown.expected(claude, "new"),
            Some(vec![Weekly, FableWeekly])
        );
        assert_eq!(shown.expected(codex, "three"), None);
        shown.remember(claude, &"two".into(), vec![FiveHour, Weekly], &known);
        assert_eq!(
            shown.expected(claude, "new"),
            Some(vec![FiveHour, Weekly, FableWeekly])
        );
        shown.remember(codex, &"three".into(), Vec::new(), &known);
        assert_eq!(shown.expected(codex, "three"), Some(Vec::new()));
        assert_eq!(Shown::read(Some(&shown.text())), shown);
        // Another's reading forgets one that is gone.
        assert!(shown.remember(
            claude,
            &"one".into(),
            vec![Weekly, FableWeekly],
            &fleet(&["one"])
        ));
        assert_eq!(shown.expected(codex, "three"), None);
    }

    #[test]
    fn odd_hints_are_left_out() {
        let saved = r#"{ "one": { "provider": "claude", "limits": ["weekly", "daily"] },
            "two": { "provider": "other", "limits": [] }, "three": 5 }"#;
        let shown = Shown::read(Some(saved));
        assert_eq!(
            shown.expected(Provider::Claude, "one"),
            Some(vec![Slot::Weekly])
        );
        assert_eq!(shown.expected(Provider::Codex, "two"), None);
        assert_eq!(Shown::read(Some("{")), Shown::default());
    }
}
