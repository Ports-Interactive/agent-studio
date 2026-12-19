//! A sign-in can wait for a browser indefinitely. Its owner is this verified
//! session, not everyone who can see its job. Only an explicit logout drains
//! these tickets. Ordinary runs keep working after the viewer leaves.
use super::{Body, Error, Relay, Result, platform};
use crate::Job;
use async_channel::{Receiver, Sender};
use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;

#[derive(Default)]
pub(super) struct SignIns {
    open: HashMap<String, Login>,
    writes: Vec<Receiver<()>>,
}

struct Login {
    target: String,
    connection: String,
    provider: String,
}

impl Login {
    fn matches(&self, source: &str, job: &Job) -> bool {
        job.method == "signIn"
            && job.source == source
            && job.target == self.target
            && job.args["connectionId"] == self.connection
            && job.args["provider"] == self.provider
    }
}

impl Relay {
    // The receiver closes when the request ends, including on dropped futures.
    // Order logout after writes already in flight, without holding locks over IO.
    fn login_write(&self, login: Option<&str>) -> Result<Option<Sender<()>>> {
        let mut state = self.0.sign_ins.lock().unwrap();
        if login.is_some_and(|id| !state.open.contains_key(id)) {
            return Ok(None);
        }
        self.ensure_current()?;
        state.writes.retain(|pending| !pending.is_closed());
        let (send, done) = async_channel::bounded(1);
        state.writes.push(done);
        Ok(Some(send))
    }

    pub(crate) fn cancelling_login(&self, id: &str) -> Result<Option<Sender<()>>> {
        self.login_write(Some(id))
    }

    pub(crate) async fn submit_login(
        &self,
        id: &str,
        target: &str,
        args: &Value,
        submit: impl Future<Output = Result<Job>>,
    ) -> Result<Job> {
        let provider = args["provider"]
            .as_str()
            .filter(|p| matches!(*p, "claude" | "codex"))
            .ok_or(Error::InvalidRequest)?;
        let connection = args["connectionId"].as_str().ok_or(Error::InvalidRequest)?;
        let _write = self.login_write(None)?;
        let result = submit.await;
        let watch = match &result {
            Ok(job) if job.cancel || job.status.terminal() => {
                self.observed_login(job);
                false
            }
            Ok(_) => true,
            // The relay may have accepted the request before the response
            // was interrupted or the sender retired this generation.
            Err(error) => {
                error.transient() || matches!(error, Error::SignedOut | Error::InvalidResponse)
            }
        };
        if watch {
            self.0
                .sign_ins
                .lock()
                .unwrap()
                .open
                .entry(id.into())
                .or_insert_with(|| Login {
                    target: target.into(),
                    connection: connection.into(),
                    provider: provider.into(),
                });
        }
        result
    }

    pub(crate) fn missing_login(&self, id: &str) {
        self.0.sign_ins.lock().unwrap().open.remove(id);
    }

    pub(crate) fn observed_login(&self, job: &Job) {
        if job.method == "signIn" && (job.cancel || job.status.terminal()) {
            let mut state = self.0.sign_ins.lock().unwrap();
            if state
                .open
                .get(&job.id)
                .is_some_and(|login| login.matches(self.environment(), job))
            {
                state.open.remove(&job.id);
            }
        }
    }

    pub(super) async fn close_logins(&self, logout: &platform::Logout) -> Result<()> {
        let pending = std::mem::take(&mut self.0.sign_ins.lock().unwrap().writes);
        for write in pending {
            let _ = write.recv().await;
        }
        let open = std::mem::take(&mut self.0.sign_ins.lock().unwrap().open);
        let mut outcome = Ok(());
        for (id, login) in open {
            if self.close_login(logout, &id, &login).await.is_err() {
                // Attempt the other logins and always discard local credentials.
                outcome = Err(Error::StopSignIn);
            }
        }
        outcome
    }

    async fn still_open(&self, logout: &platform::Logout, id: &str, login: &Login) -> Result<bool> {
        if !logout.current()? {
            return Ok(false);
        }
        let workspace = Some(self.binding().workspace_id.as_str());
        let path = format!("v1/jobs/{id}");
        let response = self
            .0
            .client
            .send("GET", &path, Body::Empty, workspace)
            .await?;
        if response.status == 404 || !logout.current()? {
            return Ok(false);
        }
        let job = response.checked()?.json::<Job>()?;
        if job.id != id || !login.matches(self.environment(), &job) {
            return Err(Error::InvalidResponse);
        }
        Ok(!job.cancel && !job.status.terminal())
    }

    async fn close_login(&self, logout: &platform::Logout, id: &str, login: &Login) -> Result<()> {
        // Never replay a cancellation whose acknowledgement was lost. A
        // terminal sign-in may also have been read and removed by its owner.
        if !self.still_open(logout, id, login).await? {
            return Ok(());
        }
        let workspace = Some(self.binding().workspace_id.as_str());
        let path = format!("v1/jobs/{id}/cancel");
        let result = self
            .0
            .client
            .send("POST", &path, Body::Empty, workspace)
            .await
            .and_then(|response| response.checked()?.json::<Job>());
        match result {
            Ok(job)
                if job.id == id
                    && login.matches(self.environment(), &job)
                    && (job.cancel || job.status.terminal()) =>
            {
                Ok(())
            }
            Err(Error::Http(404)) => Ok(()),
            Err(error) if error.transient() || error == Error::InvalidResponse => {
                if self.still_open(logout, id, login).await? {
                    Err(Error::StopSignIn)
                } else {
                    Ok(())
                }
            }
            _ => Err(Error::StopSignIn),
        }
    }
}
