use super::*;
use serde_json::Map;

const EVERY: u64 = 2_000;
const MISSING_JOB: &str = "This job is no longer on this computer.";

impl Library {
    pub fn jobs(&self) -> Option<&Jobs> {
        self.jobs.as_ref()
    }

    /// Consume a display update for the selected job. When the selection
    /// changes, clear the previous display before applying the next update.
    pub fn take_output_update(&mut self) -> Option<crate::LogUpdate<'_>> {
        self.jobs.as_mut()?.output.take_update()
    }

    pub fn show_jobs(&mut self, computer: &str, id: &str) -> Result<(), String> {
        let shelf = self.shelf(computer).ok_or(OFFLINE)?;
        if !shelf.computer.online {
            return Err(OFFLINE.into());
        }
        let environment = shelf.screen(id).ok_or(MISSING)?.environment_id.clone();
        self.close_jobs();
        self.jobs = Some(Jobs::new(computer.into(), environment, id.into()));
        self.refresh_jobs();
        Ok(())
    }

    pub fn close_jobs(&mut self) {
        // Closing a panel only detaches its listeners. Only an explicit Stop
        // request reaches the computer as a cancellation.
        self.discard(|p| p.operation.panel());
        self.jobs = None;
        self.schedule();
    }

    pub fn distance_from_end(&mut self, pixels: f32) {
        if let Some(jobs) = &mut self.jobs {
            jobs.distance_from_end(pixels);
        }
    }

    pub fn suspend(&mut self, suspended: bool) {
        if self.suspended == suspended {
            return;
        }
        self.suspended = suspended;
        if suspended {
            self.discard(|p| matches!(p.operation, Operation::Jobs | Operation::Output { .. }));
            self.schedule();
        } else {
            self.refresh_jobs();
        }
    }

    pub fn next_wake(&self) -> Option<u64> {
        self.wake
    }

    pub(super) fn schedule(&mut self) {
        let due = self
            .jobs
            .as_ref()
            .filter(|j| j.online && !self.suspended)
            .and_then(|j| [j.list_due, j.read_due].into_iter().flatten().min());
        if self.wake == due {
            return;
        }
        self.effects.retain(|e| !matches!(e, Effect::Wake { .. }));
        self.wake = due;
        if let Some(at_ms) = due {
            self.effects.push(Effect::Wake { at_ms });
        }
    }

    /// Supply the same monotonically advancing millisecond clock to complete
    /// and tick. Only an open, visible, online jobs dialog schedules polling.
    pub fn tick(&mut self, now_ms: u64) {
        if self.wake.is_none_or(|due| due > now_ms) {
            return;
        }
        self.wake = None;
        self.effects.retain(|e| !matches!(e, Effect::Wake { .. }));
        if let Some(jobs) = self.jobs.as_ref() {
            let list = jobs.list_due.is_some_and(|deadline| deadline <= now_ms);
            let read = jobs.read_due.is_some_and(|deadline| deadline <= now_ms);
            if list {
                self.refresh_jobs();
            }
            if read {
                self.read_output(true);
            }
        }
        self.schedule();
    }

    fn panel_issue(&mut self, mut request: Value, operation: Operation) {
        let jobs = self.jobs.as_ref().unwrap();
        request["id"] = Value::String(jobs.screen.clone());
        let (computer, environment) = (jobs.computer.clone(), jobs.environment.clone());
        self.issue(&computer, &environment, request, operation);
    }

    pub fn refresh_jobs(&mut self) {
        let Some(jobs) = &mut self.jobs else {
            return;
        };
        jobs.list_due = None;
        if !self.suspended
            && jobs.online
            && !jobs.busy
            && !self
                .pending
                .values()
                .any(|p| matches!(p.operation, Operation::Jobs))
        {
            self.panel_issue(json!({"op":"jobs"}), Operation::Jobs);
        }
        self.schedule();
    }

    pub fn select_job(&mut self, id: &str) -> Result<(), String> {
        let jobs = self.jobs.as_mut().ok_or(MISSING_JOB)?;
        if !jobs.online {
            return Err(OFFLINE.into());
        }
        if !jobs.jobs.iter().any(|j| j.id == id) {
            return Err(MISSING_JOB.into());
        }
        jobs.select(Some(id.to_string()));
        self.discard(|p| matches!(p.operation, Operation::Output { .. }));
        self.read_output(false);
        Ok(())
    }

    fn read_output(&mut self, wait: bool) {
        let Some(jobs) = &mut self.jobs else {
            return;
        };
        jobs.read_due = None;
        if jobs.online
            && !self.suspended
            && !jobs.output_done
            && !self
                .pending
                .values()
                .any(|p| matches!(p.operation, Operation::Output { .. }))
            && let Some(shown) = jobs.shown()
        {
            let wait = wait && shown.running();
            let job = shown.id.clone();
            let after = jobs.next;
            self.panel_issue(
                json!({"op":"output","job":job,"after":after,"wait":wait,"peek":true}),
                Operation::Output { job, after, wait },
            );
        }
        self.schedule();
    }

    fn prepare_change(&mut self) -> Result<(), String> {
        let jobs = self.jobs.as_mut().ok_or(MISSING_JOB)?;
        if !jobs.online || self.suspended {
            return Err(OFFLINE.into());
        }
        if jobs.busy {
            return Err("A job change is still being saved.".into());
        }
        jobs.busy = true;
        jobs.list_error = None;
        jobs.list_due = None;
        self.discard(|p| matches!(p.operation, Operation::Jobs));
        self.schedule();
        Ok(())
    }

    pub fn stop(&mut self, job: &str) -> Result<(), String> {
        let jobs = self.jobs.as_ref().ok_or(MISSING_JOB)?;
        if !jobs.jobs.iter().any(|j| j.id == job && j.running()) {
            return Err("This job is not running.".into());
        }
        self.prepare_change()?;
        self.panel_issue(
            json!({"op":"stop","job":job}),
            Operation::Stop(job.to_string()),
        );
        Ok(())
    }

    pub fn forget(&mut self, job: &str) -> Result<(), String> {
        let jobs = self.jobs.as_ref().ok_or(MISSING_JOB)?;
        if !jobs.jobs.iter().any(|j| j.id == job && !j.running()) {
            return Err("Only finished jobs can be removed.".into());
        }
        self.prepare_change()?;
        self.panel_issue(
            json!({"op":"forget","job":job}),
            Operation::Forget(job.to_string()),
        );
        Ok(())
    }

    /// Start a declared action of the current screen. The screen host checks
    /// its saved parameter types, execution place and owning directory.
    pub fn start_action(
        &mut self,
        action: &str,
        params: Map<String, Value>,
        keep: bool,
    ) -> Result<(), String> {
        let valid = |s: &str| {
            s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        };
        if !valid(action) || params.keys().any(|p| !valid(p)) {
            return Err("Invalid screen action.".into());
        }
        self.prepare_change()?;
        self.panel_issue(
            json!({"op":"start","action":action,"params":params,"keep":keep}),
            Operation::Start,
        );
        Ok(())
    }

    pub(super) fn note_running(&mut self) {
        if let Some(panel) = &self.jobs
            && panel.listed
            && let Some(shelf) = self
                .shelves
                .iter_mut()
                .find(|s| s.computer.id == panel.computer)
        {
            shelf.set_running(&panel.screen, panel.running());
        }
    }

    fn list_result(&mut self, result: Result<Value, String>, now_ms: u64) {
        let jobs = self.jobs.as_mut().unwrap();
        jobs.list_due = Some(now_ms.saturating_add(EVERY));
        let selected = match result
            .and_then(parse::<Listing>)
            .and_then(|list| jobs.replace(list))
        {
            Ok(selected) => selected,
            Err(e) => {
                jobs.list_error = Some(e);
                return;
            }
        };
        if selected {
            self.discard(|p| matches!(p.operation, Operation::Output { .. }));
        }
        self.note_running();
        self.read_output(false);
    }

    fn output_result(
        &mut self,
        result: Result<Value, String>,
        id: String,
        after: u64,
        wait: bool,
        now_ms: u64,
    ) {
        let jobs = self.jobs.as_mut().unwrap();
        if jobs.selected.as_ref() != Some(&id) || jobs.next != after {
            return;
        }
        let advanced = match result
            .and_then(parse::<Output>)
            .and_then(|o| jobs.append(&id, after, o))
        {
            Ok(advanced) => advanced,
            Err(e) => {
                jobs.output_error = Some(e);
                return;
            }
        };
        // Old hosts can answer an empty wait immediately. Pace the next read,
        // while still draining all available output without a polling delay.
        let continue_now = !jobs.output_done && (advanced || !wait);
        if !jobs.output_done && !continue_now {
            jobs.read_due = Some(now_ms.saturating_add(125));
        }
        self.note_running();
        if continue_now {
            self.read_output(true);
        }
    }

    fn changed_job(&mut self, operation: Operation, result: Result<Value, String>, now_ms: u64) {
        let jobs = self.jobs.as_mut().unwrap();
        jobs.busy = false;
        jobs.list_due = Some(now_ms.saturating_add(EVERY));
        let mut selection = false;
        let response = result.and_then(|value| -> Result<(), String> {
            match operation {
                Operation::Stop(id) => {
                    let job: Job = parse(value)?;
                    if job.id != id {
                        return Err(INVALID.into());
                    }
                    jobs.update(job);
                }
                Operation::Forget(id) => {
                    if !value.is_object() {
                        return Err(INVALID.into());
                    }
                    jobs.jobs.retain(|job| job.id != id);
                    if jobs.selected.as_ref() == Some(&id) {
                        selection = true;
                        jobs.select(jobs.jobs.first().map(|job| job.id.clone()));
                    }
                }
                Operation::Start => {
                    let job: Job = parse(value)?;
                    if !valid_id(&job.id) {
                        return Err(INVALID.into());
                    }
                    selection = true;
                    jobs.listed = true;
                    jobs.jobs.retain(|j| j.id != job.id);
                    jobs.select(Some(job.id.clone()));
                    jobs.jobs.insert(0, job);
                }
                _ => unreachable!(),
            }
            Ok(())
        });
        if let Err(error) = response {
            jobs.list_error = Some(error);
            return;
        }
        if selection {
            self.discard(|p| matches!(p.operation, Operation::Output { .. }));
        }
        self.note_running();
        self.read_output(false);
    }

    pub(super) fn panel_response(
        &mut self,
        operation: Operation,
        result: Result<Value, String>,
        now_ms: u64,
    ) {
        if self.jobs.is_none() {
            return;
        }
        match operation {
            Operation::Jobs => self.list_result(result, now_ms),
            Operation::Output { job, after, wait } => {
                self.output_result(result, job, after, wait, now_ms)
            }
            change => self.changed_job(change, result, now_ms),
        }
    }
}
