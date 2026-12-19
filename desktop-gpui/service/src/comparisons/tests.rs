use super::*;
use studio_domain::{Message, iso};

fn fixture() -> (Store, Chat, Comparison, String) {
    let now = millis();
    let conn = studio_domain::Connection {
        id: new_id(),
        environment_id: new_id(),
        account_id: new_id(),
        profile: "existing".into(),
        extra: Default::default(),
    };
    let settings = Settings {
        connection_id: Some(conn.id.clone()),
        ..Default::default()
    };
    let mut store = Store::default();
    store.meta_mut().fleet.connections.push(conn);
    let mut active = Chat::new(settings.clone(), None, now);
    active
        .messages
        .push(Message::user("prompt".into(), now).into());
    let mut target = active.clone();
    target.id = new_id();
    let mut last = target.clone();
    last.id = new_id();
    let reply = Message::reply(settings, now);
    let run = reply.run_id.clone().unwrap();
    active.messages.push(reply.into());
    let value = json!({
        "id":new_id(),"createdAt":iso(now),"at":iso(now),"isolation":"standalone","oneAtATime":true,
        "runs":[{"conversationId":active.id},{"conversationId":target.id},{"conversationId":last.id}]
    });
    let comparison = Comparison::read(&value).unwrap();
    comparison.save(store.meta_mut()).unwrap();
    for chat in [active.clone(), target, last] {
        store.load(chat, vec![]).unwrap();
    }
    Arc::make_mut(active.messages.last_mut().unwrap()).finish(Status::Complete, None, None);
    (store, active, comparison, run)
}

#[test]
fn loading_an_old_terminal_row_or_replacing_history_never_authorizes_a_run() {
    let (mut store, done, _, run) = fixture();
    let mut sequences = Sequences::load(&store.meta);
    assert!(sequences.transition(&store, &done).is_none());
    sequences.live = true;
    assert_eq!(
        sequences.transition(&store, &done),
        Some((done.id.clone(), run.clone()))
    );
    let mut other = done.clone();
    Arc::make_mut(other.messages.last_mut().unwrap()).id = new_id();
    assert!(sequences.transition(&store, &other).is_none());
    let mut newer = done.clone();
    Arc::make_mut(newer.messages.last_mut().unwrap()).run_id = Some(new_id());
    assert!(sequences.transition(&store, &newer).is_none());
    store
        .receive(
            None,
            vec![done.clone().into()],
            &[],
            Default::default(),
            true,
        )
        .unwrap();
    assert!(sequences.transition(&store, &done).is_none());
}

#[test]
fn never_skip_a_remote_slot_or_submit_an_edited_prompt_after_a_slow_save() {
    let (mut store, done, mut cmp, run) = fixture();
    let owner = done.id.clone();
    store
        .receive(None, vec![done.into()], &[], Default::default(), true)
        .unwrap();
    let ids = cmp.ids().map(str::to_string).collect::<Vec<_>>();
    let index = ComparisonIndex::read(&store.meta).unwrap();
    assert!(Advance::prepare(&store, &index, &owner, &run, |c| c.id == ids[2]).is_none());
    let advance = Advance::prepare(&store, &index, &owner, &run, |c| c.id == ids[1]).unwrap();
    store.saved(advance.revision);
    assert_eq!(advance.target(&store, &index), Some(ids[1].clone()));
    let _pinned = store.snapshot(&ids[1]);
    store.edit(&ids[1]).unwrap().messages[0] = Message::user("changed".into(), millis()).into();
    assert!(advance.target(&store, &index).is_none());
    let after = Advance::prepare(&store, &index, &owner, &run, |_| true).unwrap();
    cmp.removed(millis());
    cmp.save(store.meta_mut()).unwrap();
    let index = ComparisonIndex::read(&store.meta).unwrap();
    assert!(after.target(&store, &index).is_none());
    assert!(Advance::prepare(&store, &index, &owner, &run, |_| true).is_none());
}

#[test]
fn login_on_a_reassigned_connection_cannot_submit_the_previous_accounts_prompt() {
    let (mut store, done, _, run) = fixture();
    let owner = done.id.clone();
    store
        .receive(None, vec![done.into()], &[], Default::default(), true)
        .unwrap();
    let index = ComparisonIndex::read(&store.meta).unwrap();
    let advance = Advance::prepare(&store, &index, &owner, &run, |_| true).unwrap();
    assert!(advance.target(&store, &index).is_some());
    store.meta_mut().fleet.connections[0].account_id = new_id();
    assert!(advance.target(&store, &index).is_none());
}

#[test]
fn missing_members_and_parallel_comparisons_do_not_trigger_an_extra_turn() {
    let (mut store, done, mut cmp, run) = fixture();
    let owner = done.id.clone();
    store
        .receive(None, vec![done.into()], &[], Default::default(), true)
        .unwrap();
    cmp.one_at_a_time = false;
    cmp.save(store.meta_mut()).unwrap();
    assert!(
        Advance::prepare(
            &store,
            &ComparisonIndex::read(&store.meta).unwrap(),
            &owner,
            &run,
            |_| true
        )
        .is_none()
    );
    cmp.one_at_a_time = true;
    cmp.runs[1].conversation_id = new_id();
    cmp.save(store.meta_mut()).unwrap();
    assert!(
        Advance::prepare(
            &store,
            &ComparisonIndex::read(&store.meta).unwrap(),
            &owner,
            &run,
            |_| true
        )
        .is_none()
    );
}

fn partial() -> (Store, Sequences, Chat, Chat, String, String) {
    let (mut store, done, cmp, run) = fixture();
    let owner = done.id.clone();
    let mut sequences = Sequences::load(&store.meta);
    sequences.live = true;
    let a = store.get(&cmp.runs[1].conversation_id).unwrap().clone();
    let b = store.get(&cmp.runs[2].conversation_id).unwrap().clone();
    store.remove(&a.id).unwrap();
    store.remove(&b.id).unwrap();
    assert_eq!(
        sequences.transition(&store, &done),
        Some((owner.clone(), run.clone()))
    );
    store
        .receive(None, vec![done.into()], &[], Default::default(), true)
        .unwrap();
    assert!(sequences.hold_partial(&store, &owner, &run));
    sequences.sync_status(2, false);
    assert!(sequences.arrived(&store).is_empty());
    (store, sequences, a, b, owner, run)
}

#[test]
fn a_remote_lead_may_finish_before_both_of_its_waiting_siblings_arrive() {
    let (mut store, mut sequences, a, b, owner, run) = partial();
    store.load(b, vec![]).unwrap();
    sequences.sync_status(1, false);
    assert!(sequences.arrived(&store).is_empty());
    store.load(a.clone(), vec![]).unwrap();
    assert_eq!(sequences.arrived(&store), [(owner.clone(), run.clone())]);
    sequences.sync_status(0, false);
    assert!(sequences.arrived(&store).is_empty());
    let index = sequences.index.as_ref().unwrap();
    let advance = Advance::prepare(&store, index, &owner, &run, |_| true).unwrap();
    assert_eq!(advance.target(&store, index), Some(a.id));
}

#[test]
fn interrupted_downloads_cannot_replay_old_or_edited_comparisons() {
    for cause in [
        "deleted", "edited", "missing", "conflict", "account", "removed",
    ] {
        let (mut store, mut sequences, a, b, _, _) = partial();
        let id = a.id.clone();
        store.load(a, vec![]).unwrap();
        assert!(sequences.arrived(&store).is_empty());
        match cause {
            "deleted" => sequences.removed(&b.id),
            "edited" => {
                store.edit(&id).unwrap().messages[0] = Message::user("new".into(), millis()).into()
            }
            "missing" => sequences.sync_status(0, false),
            "conflict" => sequences.sync_status(1, true),
            "account" => store.meta_mut().fleet.connections[0].account_id = new_id(),
            "removed" => {
                let mut cmp = sequences.index.as_ref().unwrap().of(&id).unwrap().clone();
                cmp.removed(millis());
                cmp.save(store.meta_mut()).unwrap();
                sequences.update(&store.meta);
            }
            _ => unreachable!(),
        }
        store.load(b, vec![]).unwrap();
        assert!(
            sequences.arrived(&store).is_empty(),
            "launched after {cause}"
        );
        assert!(sequences.arriving.is_empty());
    }
}
