use super::*;
use async_channel::unbounded;
use studio_domain::Settings;

type Marker = Arc<()>;

fn deliver(
    pending: &mut Pending<Marker>,
    send: &async_channel::Sender<Envelope>,
    row: &Arc<Chat>,
    deleted: bool,
) -> (Receipt, Weak<()>) {
    let marker = Arc::new(());
    let weak = Arc::downgrade(&marker);
    let previous = BTreeMap::from([(row.id.clone(), marker)]);
    let receipt = if deleted {
        pending.issue(7, send, previous, &[], std::slice::from_ref(&row.id))
    } else {
        pending.issue(7, send, previous, std::slice::from_ref(row), &[])
    };
    (receipt, weak)
}

fn consume(
    pending: &mut Pending<Marker>,
    rx: &async_channel::Receiver<Envelope>,
    generation: usize,
) {
    let Envelope {
        generation: from,
        action,
    } = rx.try_recv().unwrap();
    let Action::Observed(report) = action else {
        panic!("unexpected action")
    };
    if from == generation {
        pending.observed(report);
    }
}

#[test]
fn the_applied_row_retires_only_its_own_predecessor() {
    let (tx, rx) = unbounded();
    let mut pending = Pending::default();
    let mut store = Store::default();
    let first = Arc::new(Chat::new(Settings::default(), None, 1));
    let second = Arc::new(first.as_ref().clone());
    let (received, base) = deliver(&mut pending, &tx, &first, false);
    let (later, middle) = deliver(&mut pending, &tx, &second, false);
    store
        .receive(None, vec![first.clone()], &[], Default::default(), false)
        .unwrap();
    received.applied(&store);
    consume(&mut pending, &rx, 7);
    assert!(base.upgrade().is_none());
    assert!(middle.upgrade().is_some());
    store.edit(&first.id).unwrap().title = "Local edit".into();
    store
        .receive(None, vec![second.clone()], &[], Default::default(), false)
        .unwrap();
    later.applied(&store);
    consume(&mut pending, &rx, 7);
    let prior = pending.take(&first.id).unwrap();
    assert!(Weak::ptr_eq(&middle, &Arc::downgrade(&prior)));
    drop(prior);
    assert!(middle.upgrade().is_none());
    assert!(pending.rows.is_empty());
}

#[test]
fn skipped_updates_keep_just_the_first_until_publication_or_a_confirmed_delete() {
    let (tx, rx) = unbounded();
    let mut pending = Pending::default();
    let store = Store::default();
    let row = Arc::new(Chat::new(Settings::default(), None, 1));
    let (first, initial) = deliver(&mut pending, &tx, &row, false);
    let (second, redundant) = deliver(&mut pending, &tx, &row, false);
    first.applied(&store);
    second.applied(&store);
    consume(&mut pending, &rx, 7);
    consume(&mut pending, &rx, 7);
    assert!(initial.upgrade().is_some());
    assert!(redundant.upgrade().is_none());
    let (delete, final_row) = deliver(&mut pending, &tx, &row, true);
    delete.applied(&store);
    consume(&mut pending, &rx, 7);
    assert!(initial.upgrade().is_none());
    assert!(final_row.upgrade().is_none());
    assert!(pending.rows.is_empty());
}

#[test]
fn failed_delivery_and_disconnect_release_rows_even_when_an_old_receipt_arrives() {
    let (tx, rx) = unbounded();
    let mut pending = Pending::default();
    let row = Arc::new(Chat::new(Settings::default(), None, 1));
    let (invalid, prior) = deliver(&mut pending, &tx, &row, false);
    drop(invalid);
    consume(&mut pending, &rx, 7);
    assert!(prior.upgrade().is_none());
    let (stale, old) = deliver(&mut pending, &tx, &row, false);
    drop(pending);
    assert!(old.upgrade().is_none());
    let mut pending = Pending::default();
    let (current, live) = deliver(&mut pending, &tx, &row, false);
    drop(stale);
    consume(&mut pending, &rx, 8);
    assert!(live.upgrade().is_some());
    drop(rx);
    drop(current);
    drop(pending);
    assert!(live.upgrade().is_none());
}

#[test]
fn an_earlier_receipt_cannot_clear_the_correction_for_an_already_processed_edit() {
    let (tx, rx) = unbounded();
    let mut pending = Pending::default();
    let row = Arc::new(Chat::new(Settings::default(), None, 1));
    let (first, base) = deliver(&mut pending, &tx, &row, false);
    drop(pending.take(&row.id));
    assert!(base.upgrade().is_none());
    let (later, prior) = deliver(&mut pending, &tx, &row, false);
    drop(first);
    consume(&mut pending, &rx, 7);
    assert!(prior.upgrade().is_some());
    drop(later);
    consume(&mut pending, &rx, 7);
    assert!(prior.upgrade().is_none());
}
