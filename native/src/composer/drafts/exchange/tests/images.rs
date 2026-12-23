//! The images of a draft reach the relay before the other devices hear of them.
use super::*;

#[gpui_kit::test]
fn an_image_is_named_once_the_relay_holds_it(cx: &mut TestAppContext) {
    let relay = Relay::new(true);
    let (desktop, phone) = (device(&relay, 0, cx), device(&relay, 0, cx));
    let arrive = held_uploads(&phone);
    at!(cx, phone.write("What is in this photo?"));
    at!(cx, phone.attach("photo"));
    phone.run(cx);
    desktop.run(cx);
    assert_eq!(desktop.text(), "What is in this photo?");
    assert!(desktop.images().is_empty(), "its text waits for none");
    // So does one written as its window closes, which may have no time for more than that.
    at!(cx, phone.write("What is in this photo of mine?"));
    at!(cx, phone.attach("another"));
    phone.unanswered.set(true);
    phone.run(cx);
    let text = relay.borrow().drafts()[0]["text"].clone();
    assert_eq!(text, "What is in this photo of mine?");
    at!(cx, phone.remove("another"));
    at!(cx, phone.restart());
    phone.unanswered.set(false);
    phone.run(cx);
    at!(cx, phone.write("What is in this photo?"));
    phone.run(cx);
    desktop.run(cx);
    // Edited on the desktop meanwhile, which takes nothing from the phone.
    at!(cx, desktop.write("What is in this photo? In one line."));
    desktop.run(cx);
    phone.run(cx);
    assert_eq!(phone.text(), "What is in this photo? In one line.");
    assert_eq!(phone.images(), ["photo"]);
    arrives(&arrive, cx);
    desktop.run(cx);
    assert_eq!(desktop.images(), ["photo"]);
    assert_eq!(desktop.text(), "What is in this photo? In one line.");
    // It went once, however often the draft did, and one removed before its turn does not go.
    phone.uploads.borrow_mut().clear();
    at!(cx, phone.write("And who took it?"));
    phone.run(cx);
    assert!(phone.uploads.borrow().is_empty());
    at!(cx, phone.attach("slow"));
    at!(cx, phone.attach("wrong one"));
    phone.run(cx);
    at!(cx, phone.remove("wrong one"));
    *phone.uploading.borrow_mut() = None;
    arrives(&arrive, cx);
    phone.run(cx);
    assert_eq!(*phone.uploads.borrow(), ["slow"]);

    // Sent from the desktop, it leaves the phone with its text, also where its app was closed.
    at!(cx, phone.restart());
    desktop.run(cx);
    at!(cx, desktop.sends());
    desktop.run(cx);
    phone.run(cx);
    assert_eq!((phone.text(), phone.images()), (String::new(), vec![]));
    let drafts = relay.borrow().drafts();
    let left = json!([{ "key": chat().as_str(), "updatedAt": drafts[0]["updatedAt"],
        "cleared": true, "images": [] }]);
    assert_eq!(drafts, left);
}

#[gpui_kit::test]
fn images_alone_show_and_what_either_side_does_to_them_follows(cx: &mut TestAppContext) {
    let relay = Relay::new(true);
    let (desktop, phone) = (device(&relay, 0, cx), device(&relay, 0, cx));
    at!(cx, desktop.attach("one"));
    desktop.run(cx);
    phone.run(cx);
    assert_eq!(
        (phone.text(), phone.images()),
        (String::new(), vec!["one".into()])
    );
    // To an app from before images in drafts it is a cleared draft.
    let drafts = relay.borrow().drafts();
    assert_eq!(drafts[0]["cleared"], true);
    assert_eq!(names(&drafts[0]["images"]), ["one"]);
    at!(cx, phone.attach("two"));
    phone.run(cx);
    desktop.run(cx);
    assert_eq!(desktop.images(), ["one", "two"]);
    assert_eq!(*desktop.uploads.borrow(), ["one"]);
    // Two devices at once: what each attached stays, what either removed goes.
    at!(cx, desktop.remove("one"));
    at!(cx, desktop.attach("three"));
    at!(cx, phone.attach("four"));
    at!(cx, phone.write("All of these"));
    phone.run(cx);
    desktop.run(cx);
    phone.run(cx);
    for own in [&desktop, &phone] {
        assert_eq!(own.images(), ["two", "four", "three"]);
        assert_eq!(own.text(), "All of these");
    }
    // Sent on one while the other adds to it: what was sent goes, and the rest stays.
    at!(cx, desktop.sends());
    at!(cx, phone.attach("five"));
    desktop.run(cx);
    phone.run(cx);
    desktop.run(cx);
    for own in [&desktop, &phone] {
        assert_eq!(
            (own.text(), own.images()),
            (String::new(), vec!["five".into()])
        );
    }
}

#[gpui_kit::test]
fn an_image_named_without_hearing_so_comes_back_as_the_one_it_is(cx: &mut TestAppContext) {
    let relay = Relay::new(true);
    let (desktop, phone) = (device(&relay, 0, cx), device(&relay, 0, cx));
    let arrive = held_uploads(&phone);
    at!(cx, phone.write("Look"));
    at!(cx, phone.attach("photo"));
    phone.run(cx);
    // The answer to the draft that names it is lost, and the app closes before it looks again.
    phone.loses_answers.set(true);
    arrives(&arrive, cx);
    assert_eq!(names(&relay.borrow().drafts()[0]["images"]), ["photo"]);
    at!(cx, phone.restart());
    phone.loses_answers.set(false);
    desktop.run(cx);
    at!(cx, desktop.write("Look, seen"));
    desktop.run(cx);
    phone.run(cx);
    for own in [&desktop, &phone] {
        assert_eq!(
            (own.text(), own.images()),
            ("Look, seen".into(), vec!["photo".into()])
        );
    }
}

#[gpui_kit::test]
fn an_app_or_a_relay_that_knows_of_no_images_takes_none_away(cx: &mut TestAppContext) {
    let relay = Relay::new(true);
    let (desktop, phone) = (device(&relay, 0, cx), device(&relay, 0, cx));
    at!(cx, phone.write("Look"));
    at!(cx, phone.attach("photo"));
    phone.run(cx);
    desktop.run(cx);
    // An earlier app writes on, and then empties it, with no word of its image.
    let edit = |more: Value| {
        let last = relay.borrow().drafts()[0]["updatedAt"].as_i64().unwrap();
        let mut draft = json!({ "key": chat().as_str(), "updatedAt": last + 1, "base": last });
        let more = more.as_object().unwrap().clone();
        draft.as_object_mut().unwrap().extend(more);
        relay.borrow_mut().write(vec![draft], 0, START);
    };
    let settle = |cx: &mut TestAppContext| {
        for own in [&phone, &desktop, &phone, &desktop] {
            own.run(cx);
        }
    };
    for (said, text) in [
        (json!({ "text": "Look at this" }), "Look at this"),
        (json!({ "cleared": true }), ""),
    ] {
        edit(said);
        settle(cx);
        for own in [&desktop, &phone] {
            assert_eq!(
                (own.text(), own.images()),
                (text.into(), vec!["photo".into()])
            );
        }
        assert_eq!(names(&relay.borrow().drafts()[0]["images"]), ["photo"]);
    }
    // One removed here as it writes goes, though the version it wrote said nothing of it.
    at!(cx, desktop.remove("photo"));
    edit(json!({ "text": "Never mind" }));
    for own in [&desktop, &phone, &desktop, &phone] {
        own.run(cx);
    }
    for own in [&desktop, &phone] {
        assert_eq!((own.text(), own.images()), ("Never mind".into(), vec![]));
    }

    // A relay from before them is told of none, and they stay on their device.
    let before = Relay::new(false);
    let (old, other) = (device(&before, 0, cx), device(&before, 0, cx));
    at!(cx, old.write("Stays here"));
    at!(cx, old.attach("photo"));
    old.run(cx);
    other.run(cx);
    assert_eq!(
        (other.text(), other.images()),
        ("Stays here".into(), vec![])
    );
    assert!(!before.borrow().drafts().to_string().contains("images"));
    at!(cx, other.sends());
    other.run(cx);
    old.run(cx);
    assert_eq!(
        (old.text(), old.images()),
        (String::new(), vec!["photo".into()])
    );
    assert!(old.uploads.borrow().is_empty());
}

#[gpui_kit::test]
fn an_image_that_fails_goes_again_ever_later(cx: &mut TestAppContext) {
    let relay = Relay::new(true);
    let (desktop, phone) = (device(&relay, 0, cx), device(&relay, 0, cx));
    let tries: Rc<RefCell<Vec<Millis>>> = Rc::default();
    let fails = |failure: Failure| -> Uploads {
        let tries = tries.clone();
        Rc::new(move |cx| {
            let tries = tries.clone();
            async move {
                tries.borrow_mut().push(cx.update(|cx| time(cx)));
                Err(failure)
            }
            .boxed_local()
        })
    };
    *phone.uploading.borrow_mut() = Some(fails(Failure::Lost));
    at!(cx, phone.write("Look"));
    at!(cx, phone.attach("photo"));
    phone.run(cx);
    for step in 0..3600 {
        pass(1000, cx);
        // Writing on does not bring it forward.
        if step % 50 == 0 {
            at!(cx, phone.write(&format!("Look {step}")));
        }
    }
    let seconds = |tries: &[Millis]| -> Vec<Millis> {
        let from = tries[0];
        tries.iter().map(|at| (at - from) / 1000).collect()
    };
    let after = seconds(&tries.borrow());
    assert_eq!(after[..7], [0, 10, 30, 70, 150, 310, 630]);
    assert!(after.windows(2).all(|pair| pair[1] - pair[0] <= 601));
    *phone.uploading.borrow_mut() = None;
    pass(601_000, cx);
    desktop.run(cx);
    assert_eq!(desktop.images(), ["photo"]);

    // One the relay refuses goes once, and stays where it was attached.
    *phone.uploading.borrow_mut() = Some(fails(Failure::Refused));
    phone.uploads.borrow_mut().clear();
    at!(cx, phone.attach("huge"));
    phone.run(cx);
    pass(3_600_000, cx);
    assert_eq!(*phone.uploads.borrow(), ["huge"]);
    assert_eq!(phone.images(), ["photo", "huge"]);
    desktop.run(cx);
    assert_eq!(desktop.images(), ["photo"]);
}

#[gpui_kit::test]
fn the_relay_holds_an_image_again_before_a_draft_names_it_long_after(cx: &mut TestAppContext) {
    let relay = Relay::new(true);
    let (desktop, phone) = (device(&relay, 0, cx), device(&relay, 0, cx));
    let sweep = |cx: &mut TestAppContext| {
        let now = cx.update(|cx| time(cx));
        relay.borrow_mut().sweep(now);
        relay.borrow().images.len()
    };
    // The phone sleeps between the image's arrival and the draft that names it.
    let arrive = held_uploads(&phone);
    at!(cx, phone.write("Look"));
    at!(cx, phone.attach("photo"));
    phone.run(cx);
    *phone.uploading.borrow_mut() = None;
    let asleep = phone.clone();
    *phone.arrived.borrow_mut() = Some(Box::new(move |_| asleep.online.set(false)));
    arrives(&arrive, cx);
    pass(2 * DAY, cx);
    assert_eq!(relay.borrow().images.len(), 1);
    assert_eq!(sweep(cx), 0);
    phone.online.set(true);
    phone.run(cx);
    desktop.run(cx);
    assert_eq!(desktop.images(), ["photo"]);
    // While a draft names it, it stays there, and for a day after it was sent.
    pass(5 * DAY, cx);
    assert_eq!(sweep(cx), 1);
    at!(cx, phone.sends());
    phone.run(cx);
    assert_eq!(sweep(cx), 1);
    pass(DAY + 1000, cx);
    assert_eq!(sweep(cx), 0);

    // The app closed once the image was there, before its draft named it.
    at!(cx, phone.write("And this"));
    phone.run(cx);
    at!(cx, phone.attach("second"));
    let closes = phone.clone();
    *phone.arrived.borrow_mut() = Some(Box::new(move |cx| closes.restart(cx)));
    phone.run(cx);
    assert_eq!(relay.borrow().images.len(), 1);
    phone.run(cx);
    assert_eq!(*phone.uploads.borrow(), ["photo", "photo", "second"]);
    desktop.run(cx);
    assert_eq!(desktop.images(), ["second"]);
    // A relay that lost its images gets them again from a device that has them.
    relay.borrow_mut().images.clear();
    at!(cx, phone.restart());
    phone.run(cx);
    assert_eq!(relay.borrow().images.len(), 1);
    assert_eq!([phone.images(), desktop.images()], [["second"], ["second"]]);
}
