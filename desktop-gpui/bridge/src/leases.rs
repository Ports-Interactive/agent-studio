//! Claiming a job starts a relay lease. A host can be waiting for its
//! workspace save, a provider, a file transfer, or a final status write.
//! Keep that lease visible to the independent heartbeat until delivery ends.
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};
use studio_relay::Job;

#[derive(Clone, Default)]
pub(crate) struct Leases(Arc<Mutex<HashMap<String, usize>>>);

pub(crate) struct Claim {
    pub job: Job,
    pub lease: Lease,
}

pub(crate) struct Lease {
    owner: Leases,
    id: String,
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut held = self.owner.0.lock().unwrap();
        if let Some(count) = held.get_mut(&self.id) {
            *count -= 1;
            if *count == 0 {
                held.remove(&self.id);
            }
        }
    }
}

impl Leases {
    pub(crate) fn acquire(&self, jobs: Vec<Job>) -> Vec<Claim> {
        jobs.into_iter()
            .map(|job| {
                let id = job.id.clone();
                *self.0.lock().unwrap().entry(id.clone()).or_default() += 1;
                Claim {
                    job,
                    lease: Lease {
                        owner: self.clone(),
                        id,
                    },
                }
            })
            .collect()
    }

    pub(crate) fn advertise(&self, details: &mut Value) {
        let held = self.0.lock().unwrap();
        if held.is_empty() {
            return;
        }
        if !details.is_object() {
            *details = json!({});
        }
        if !details["running"].is_array() {
            details["running"] = json!([]);
        }
        let running = details["running"].as_array_mut().unwrap();
        let known = running
            .iter()
            .filter_map(Value::as_str)
            .collect::<HashSet<_>>();
        let mut extra = held
            .keys()
            .filter(|k| !known.contains(k.as_str()))
            .cloned()
            .collect::<Vec<_>>();
        extra.sort_unstable();
        running.extend(extra.into_iter().map(Value::String));
    }
}

#[cfg(test)]
mod tests {
    use super::Leases;
    use serde_json::{Value, json};
    use studio_relay::Job;

    fn job(id: &str) -> Job {
        serde_json::from_value(json!({"id":id,"target":"desktop","source":"remote",
            "method":"signIn","status":"running","args":{},"events":[],"cancel":false}))
        .unwrap()
    }

    #[test]
    fn a_claim_lives_until_its_last_owner_and_never_moves_between_sessions() {
        let host = Leases::default();
        let next = Leases::default();
        let mut requests = host.acquire(vec![job("login"), job("files"), job("local")]);
        let duplicate = host.acquire(vec![job("login")]);
        let inspect = || {
            let mut details = json!({"running":["local"],"monitoring":["chat"]});
            host.advertise(&mut details);
            assert_eq!(details["monitoring"], json!(["chat"]));
            details["running"].clone()
        };
        assert_eq!(inspect(), json!(["local", "files", "login"]));
        let mut fresh = Value::Null;
        next.advertise(&mut fresh);
        assert!(fresh.is_null());
        let login = requests.remove(0);
        drop(requests);
        assert_eq!(inspect(), json!(["local", "login"]));
        drop(duplicate);
        assert_eq!(inspect(), json!(["local", "login"]));
        let mut first = Value::Null;
        host.advertise(&mut first);
        assert_eq!(first, json!({"running":["login"]}));
        drop(login);
        assert_eq!(inspect(), json!(["local"]));
    }
}
