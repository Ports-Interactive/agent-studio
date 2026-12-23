//! What is written on one device shows on the others, whichever of them hears of it when.
use super::*;

#[gpui_kit::test]
fn a_draft_shows_on_the_others_which_go_on_with_it(cx: &mut TestAppContext) {
    let relay = Relay::new(false);
    let (desktop, phone) = (device(&relay, 0, cx), device(&relay, 0, cx));
    at!(cx, desktop.write("Build the importer"));
    desktop.run(cx);
    phone.run(cx);
    assert_eq!(phone.text(), "Build the importer");
    // One whose clock is an hour behind: what it writes still follows what it had seen.
    let behind = device(&relay, -3_600_000, cx);
    behind.run(cx);
    at!(cx, behind.write("Build the importer and its tests"));
    behind.run(cx);
    desktop.run(cx);
    assert_eq!(desktop.text(), "Build the importer and its tests");
    at!(cx, desktop.sends());
    desktop.run(cx);
    for other in [&phone, &behind] {
        other.run(cx);
        assert_eq!(other.text(), "");
    }
    // One whose app was closed meanwhile does not bring it back.
    let revision = relay.borrow().revision;
    at!(cx, phone.restart());
    phone.run(cx);
    assert_eq!(phone.text(), "");
    assert_eq!(relay.borrow().revision, revision);
}

#[gpui_kit::test]
fn both_texts_stay_when_two_write_before_either_hears_of_the_other(cx: &mut TestAppContext) {
    let relay = Relay::new(false);
    let (desktop, phone) = (device(&relay, 0, cx), device(&relay, 0, cx));
    at!(cx, desktop.write("Typed at the desk"));
    at!(cx, phone.write("Typed on the phone"));
    phone.run(cx);
    desktop.run(cx);
    assert_eq!(desktop.text(), "Typed on the phone\n\nTyped at the desk");
    desktop.run(cx);
    phone.run(cx);
    assert_eq!(phone.text(), desktop.text());

    // So they do when the relay hears of one while the other's is on its way.
    at!(cx, phone.write("From the phone"));
    phone.run(cx);
    desktop.run(cx);
    at!(cx, desktop.write("From the phone, at the desk"));
    let other = phone.clone();
    let meanwhile: Meanwhile = Box::new(|cx| {
        async move {
            let ran = cx.update(|cx| {
                other.write("From the phone, on the move", cx);
                other.begin(true, cx)
            });
            let _ = ran.await;
        }
        .boxed_local()
    });
    *desktop.meanwhile.borrow_mut() = Some(meanwhile);
    desktop.run(cx);
    let both = "From the phone, on the move\n\nFrom the phone, at the desk";
    assert_eq!(desktop.text(), both);
    desktop.run(cx);
    phone.run(cx);
    assert_eq!(phone.text(), both);
}

#[gpui_kit::test]
fn what_is_written_follows_what_the_relay_took_without_saying_so(cx: &mut TestAppContext) {
    let relay = Relay::new(false);
    let (desktop, phone) = (device(&relay, 0, cx), device(&relay, 0, cx));
    phone.loses_answers.set(true);
    at!(cx, phone.write("Fix the login bug"));
    phone.run(cx);
    phone.loses_answers.set(false);
    // The relay took it. What replaces it here is no other device's text.
    at!(cx, phone.write("Fix the sign-in page"));
    phone.run(cx);
    assert_eq!(phone.text(), "Fix the sign-in page");
    phone.run(cx);
    desktop.run(cx);
    assert_eq!(desktop.text(), "Fix the sign-in page");

    // Edited offline and closed: the older text the relay holds does not join it.
    phone.online.set(false);
    at!(cx, phone.write("Rework the sign-in page"));
    at!(cx, phone.restart());
    phone.online.set(true);
    phone.run(cx);
    assert_eq!(phone.text(), "Rework the sign-in page");
    desktop.run(cx);
    assert_eq!(desktop.text(), "Rework the sign-in page");

    // Sent offline and closed: the text it sent does not come back.
    phone.online.set(false);
    at!(cx, phone.sends());
    at!(cx, phone.restart());
    phone.online.set(true);
    phone.run(cx);
    desktop.run(cx);
    assert_eq!([phone.text(), desktop.text()], ["", ""]);

    // Sent offline while another device wrote on: that text stays.
    at!(cx, phone.write("One"));
    phone.run(cx);
    desktop.run(cx);
    phone.online.set(false);
    at!(cx, phone.sends());
    at!(cx, desktop.write("One and two"));
    desktop.run(cx);
    at!(cx, phone.restart());
    phone.online.set(true);
    phone.run(cx);
    assert_eq!(phone.text(), "One and two");
}

/// Found by the random run below: a clearing the relay never took reads like another device's of the
/// same moment, whose draft then stayed here alone.
#[gpui_kit::test]
fn a_draft_cleared_elsewhere_goes_here_too_whatever_was_sent_before(cx: &mut TestAppContext) {
    let relay = Relay::new(false);
    let (desktop, phone) = (device(&relay, 0, cx), device(&relay, 0, cx));
    at!(cx, desktop.write("One"));
    desktop.run(cx);
    phone.run(cx);
    at!(cx, phone.write("One and two"));
    phone.run(cx);
    // Cleared before it heard of that, so the relay does not take it.
    at!(cx, desktop.write("Three"));
    at!(cx, desktop.sends());
    drop(at!(cx, desktop.begin(false)));
    cx.run_until_parked();
    assert_eq!(desktop.text(), "One and two");
    // Its clock stands where the desktop's did.
    at!(cx, phone.sends());
    phone.run(cx);
    desktop.run(cx);
    assert_eq!(desktop.text(), "");
}

#[gpui_kit::test]
fn a_store_that_was_replaced_or_went_back_is_compared_whole(cx: &mut TestAppContext) {
    let relay = Relay::new(false);
    let (desktop, phone) = (device(&relay, 0, cx), device(&relay, 0, cx));
    at!(cx, desktop.write("Kept on the desktop"));
    desktop.run(cx);
    phone.run(cx);
    relay.swap(&Relay::new(false));
    phone.run(cx);
    assert_eq!(relay.borrow().drafts()[0]["text"], "Kept on the desktop");
    let revision = relay.borrow().revision;
    desktop.run(cx);
    assert_eq!(relay.borrow().revision, revision);

    // The backup is of before the last change, which the device that made it sends again.
    at!(cx, desktop.write("Kept on the desktop, and more"));
    desktop.run(cx);
    phone.run(cx);
    let id = relay.borrow().id.clone();
    relay.swap(&Relay::new(false));
    let earlier = json!({ "key": chat().as_str(), "text": "An hour ago", "updatedAt": 1 });
    relay.borrow_mut().write(vec![earlier], 0, 0);
    relay.borrow_mut().id = id;
    desktop.run(cx);
    phone.run(cx);
    for text in [desktop.text(), phone.text()] {
        assert_eq!(text, "Kept on the desktop, and more");
    }
    let drafts = relay.borrow().drafts();
    assert_eq!(drafts[0]["text"], "Kept on the desktop, and more");
}

/// A device that only counts what it asks of the relay.
struct Counts {
    relay: Rc<RefCell<Relay>>,
    calls: RefCell<Vec<String>>,
    draft: RefCell<Draft>,
    fails: Cell<bool>,
}

impl Device for Rc<Counts> {
    fn now(&self, cx: &App) -> Millis {
        time(cx)
    }
    fn store(&self, _: &App) -> Option<Store> {
        Some(self.relay.borrow().store())
    }
    fn read(&self, since: u64, _: &mut App) -> Task<Result<Answer, String>> {
        self.calls.borrow_mut().push(format!("read {since}"));
        Task::ready(match self.fails.get() {
            true => Err(LOST.into()),
            false => Ok(self.relay.borrow().answer(since, &[])),
        })
    }
    fn write(&self, since: u64, drafts: Vec<Value>, _: &mut App) -> Task<Result<Answer, String>> {
        let text = drafts[0]["text"].as_str().unwrap_or("cleared");
        self.calls.borrow_mut().push(format!("write {text}"));
        Task::ready(match self.fails.get() {
            true => Err(LOST.into()),
            false => Ok(self.relay.borrow_mut().write(drafts, since, START)),
        })
    }
    fn keys(&self, _: &App) -> Vec<Key> {
        let draft = self.draft.borrow();
        (!draft.content.is_empty()).then(chat).into_iter().collect()
    }
    fn entry(&self, key: &Key, _: &App) -> Option<Entry> {
        Saved::of(key, &self.draft.borrow(), None).map(Entry::of)
    }
    fn take(&self, _: Entry, _: Taken, _: &mut App) {}
    fn agreed(&self, _: &Key, _: &mut App) {}
    fn pictured(&self, _: &App) -> Vec<Key> {
        Vec::new()
    }
    fn restamp(&self, _: &Key, _: Millis, _: &mut App) {}
    fn lacking(
        &self,
        _: Vec<SharedString>,
        _: &mut App,
    ) -> Task<Result<HashSet<SharedString>, String>> {
        Task::ready(Ok(HashSet::new()))
    }
    fn upload(&self, _: Attached, _: &mut App) -> Task<Result<(), Failure>> {
        Task::ready(Ok(()))
    }
}

#[gpui_kit::test]
fn the_relay_is_asked_only_when_its_store_moved(cx: &mut TestAppContext) {
    let counts = Rc::new(Counts {
        relay: Relay::new(false),
        calls: RefCell::default(),
        draft: RefCell::default(),
        fails: Cell::default(),
    });
    let device = Rc::new(counts.clone());
    let exchange = cx.update(|cx| Exchange::new(device, cx));
    let calls = || std::mem::take(&mut *counts.calls.borrow_mut());
    let run = |cx: &mut TestAppContext| {
        cx.update(|cx| drop(exchange.update(cx, |exchange, _| exchange.run())));
        cx.run_until_parked();
    };
    let write = |text: &str, cx: &mut TestAppContext| {
        cx.update(|cx| {
            let mut draft = counts.draft.borrow_mut();
            draft.updated_at = next_stamp(draft.updated_at, time(cx));
            draft.content.text = text.to_owned().into();
            let at = draft.updated_at;
            exchange.update(cx, |exchange, cx| exchange.change(&chat(), at, cx));
        });
    };
    run(cx);
    run(cx);
    assert_eq!(calls(), ["read 0"]);
    write("a", cx);
    pass(600, cx);
    write("ab", cx);
    pass(399, cx);
    assert!(calls().is_empty());
    pass(1, cx);
    assert_eq!(calls(), ["write ab"]);
    // Its own write is nothing to read.
    run(cx);
    pass(60_000, cx);
    assert!(calls().is_empty());
    // One that fails is tried again in ten seconds, reading first what the store took after all.
    counts.fails.set(true);
    write("abc", cx);
    pass(1000, cx);
    assert_eq!(calls(), ["write abc"]);
    pass(10_000, cx);
    assert_eq!(calls(), ["read 0"]);
    counts.fails.set(false);
    pass(10_000, cx);
    assert_eq!(calls(), ["read 0", "write abc"]);
    pass(60_000, cx);
    assert!(calls().is_empty());
    // Drafts of other kinds stay on the device.
    let folder = Key::read("folder:desktop/a").unwrap();
    exchange.update(cx, |exchange, cx| exchange.change(&folder, 5, cx));
    pass(60_000, cx);
    assert!(calls().is_empty());
    // One let go of asks nothing more.
    write("abcd", cx);
    drop(exchange);
    cx.update(|_| ());
    pass(60_000, cx);
    assert!(calls().is_empty());
}

/// A saved change is what a restart reads, so both tests and the window save the same shape.
#[test]
fn a_change_saved_reads_back() {
    let draft = Draft {
        content: Content {
            text: "Kept".into(),
            ..Content::default()
        },
        updated_at: 5,
    };
    let saved = Saved::of(&chat(), &draft, None);
    let change = Change {
        at: 5,
        draft: saved,
        shared: None,
    };
    let mut file = File::default();
    file.apply(&[(chat(), change)].into_iter().collect());
    assert_eq!(File::read(&file.write(10), 10), file);
}
