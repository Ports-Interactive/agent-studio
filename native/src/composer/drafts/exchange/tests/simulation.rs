//! Devices that do anything at any time.
use super::*;

/// Numbers that look random and are the same with every run.
struct Random(u32);

impl Random {
    fn below(&mut self, most: usize) -> usize {
        let mixed = (self.0 ^ (self.0 >> 15)).wrapping_mul(2_246_822_519);
        self.0 = mixed.wrapping_add(0x6d2b_79f5);
        (self.0 >> 7) as usize % most
    }
}

/// What everybody wrote and attached, and what somebody took out of a draft they saw, or sent.
#[derive(Default)]
struct Ledger {
    written: Vec<String>,
    attached: Vec<String>,
    gone: HashSet<String>,
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

fn act(own: &Own_, random: &mut Random, ledger: &mut Ledger, cx: &mut App) {
    let text = own.text();
    // None is part of another, as w1 is of w10, which a merge takes for the same text.
    let word = format!("w{:04}", ledger.written.len());
    match random.below(14) {
        0 => {
            ledger.gone.extend(words(&text));
            ledger.gone.extend(own.images());
            own.sends(cx);
        }
        12.. => {
            let name = format!("image-{}", ledger.attached.len());
            own.attach(&name, cx);
            ledger.attached.push(name);
        }
        10 | 11 => {
            let images = own.images();
            if !images.is_empty() {
                let image = &images[random.below(images.len())];
                ledger.gone.insert(image.clone());
                own.remove(image, cx);
            }
        }
        kind => {
            let next = if kind == 1 && !text.is_empty() {
                // A word replaced, as an edit in the middle does.
                let words = words(&text);
                let old = &words[random.below(words.len())];
                ledger.gone.insert(old.clone());
                text.replacen(old, &word, 1)
            } else if kind == 2 {
                format!("{word}\n\n{text}").trim().to_owned()
            } else if text.is_empty() {
                word.clone()
            } else {
                format!("{text} {word}")
            };
            own.write(&next, cx);
            ledger.written.push(word);
        }
    }
}

fn simulate(seed: u32, cx: &mut TestAppContext) {
    let random = Rc::new(RefCell::new(Random(seed.wrapping_mul(2_654_435_761))));
    let below = |most: usize| random.borrow_mut().below(most);
    let ledger = Rc::new(RefCell::new(Ledger::default()));
    let relay = Relay::new(true);
    let devices = [0, -90_000, 45_000].map(|skew| device(&relay, skew, cx));
    for own in &devices {
        let random = random.clone();
        let uploading: Uploads = Rc::new(move |cx| {
            let kind = random.borrow_mut().below(6);
            let takes = random.borrow_mut().below(3000) as u64;
            async move {
                if kind == 0 {
                    return Err(Failure::Lost);
                }
                if kind < 4 {
                    let takes = Duration::from_millis(takes);
                    cx.background_executor().timer(takes).await;
                }
                Ok(())
            }
            .boxed_local()
        });
        *own.uploading.borrow_mut() = Some(uploading);
    }
    let sweep = |cx: &mut TestAppContext| {
        let now = cx.update(|cx| time(cx));
        relay.borrow_mut().sweep(now);
    };
    for _ in 0..90 {
        // Now and then everyone sleeps, for hours or days.
        let asleep = below(40) == 0;
        pass(
            match asleep {
                true => below(60) as Millis * 3_600_000,
                false => below(700) as Millis,
            },
            cx,
        );
        sweep(cx);
        let own = &devices[below(devices.len())];
        let other = &devices[below(devices.len())];
        match below(12) {
            0..5 => cx.update(|cx| {
                act(own, &mut random.borrow_mut(), &mut ledger.borrow_mut(), cx);
            }),
            5 => own.online.set(!own.online.get()),
            6 => cx.update(|cx| own.restart(cx)),
            _ => {
                own.loses_answers.set(below(5) == 0);
                let during = below(3);
                let same = Rc::ptr_eq(&own.0, &other.0);
                let (acts, runs) = match during {
                    1 => (Some(own.clone()), false),
                    2 if !same => (Some(other.clone()), true),
                    _ => (None, false),
                };
                let (random, ledger) = (random.clone(), ledger.clone());
                let meanwhile: Meanwhile = Box::new(move |cx| {
                    async move {
                        let Some(acts) = acts else { return };
                        let ran = cx.update(|cx| {
                            act(
                                &acts,
                                &mut random.borrow_mut(),
                                &mut ledger.borrow_mut(),
                                cx,
                            );
                            runs.then(|| acts.begin(true, cx))
                        });
                        if let Some(ran) = ran {
                            let _ = ran.await;
                        }
                    }
                    .boxed_local()
                });
                *own.meanwhile.borrow_mut() = Some(meanwhile);
                let polled = below(3) > 0;
                drop(cx.update(|cx| own.begin(polled, cx)));
                cx.run_until_parked();
                own.loses_answers.set(false);
                *own.meanwhile.borrow_mut() = None;
            }
        }
    }
    for own in &devices {
        own.online.set(true);
        *own.uploading.borrow_mut() = None;
    }
    for round in 0..10 {
        for own in &devices {
            own.run(cx);
        }
        // An image that failed waits for ten minutes at most.
        pass(if round < 5 { 600_000 } else { 0 }, cx);
        sweep(cx);
    }
    let held = relay.borrow().drafts()[0].clone();
    let last = held["text"].as_str().unwrap_or_default();
    let named = names(&held["images"]);
    for own in &devices {
        assert_eq!(own.text(), last, "seed {seed}");
        assert_eq!(own.images(), named, "seed {seed}");
    }
    // Every device can read what it shows.
    for image in held["images"].as_array().into_iter().flatten() {
        let hash = image["hash"].as_str().unwrap();
        assert!(relay.borrow().images.contains_key(hash), "seed {seed}");
    }
    let ledger = ledger.borrow();
    let left = words(last);
    let mut all = ledger.written.iter().chain(&ledger.attached);
    let lost = all
        .find(|item| !ledger.gone.contains(*item) && !left.contains(item) && !named.contains(item));
    assert_eq!(lost, None, "seed {seed}: {last} {named:?}");
    // Nothing is left to say: another exchange changes nothing.
    let revision = relay.borrow().revision;
    for own in &devices {
        own.run(cx);
    }
    assert_eq!(relay.borrow().revision, revision);
}

/// Three devices write, attach, send, close, lose the relay and its answers and sleep, and end up
/// the same without a word or an image lost. `DRAFT_SEEDS` runs more than the few of every test.
#[gpui_kit::test]
fn nothing_is_lost_whatever_happens_on_the_way(cx: &mut TestAppContext) {
    let seeds = std::env::var("DRAFT_SEEDS").ok();
    let seeds = seeds.and_then(|seeds| seeds.parse().ok()).unwrap_or(12);
    for seed in 1..=seeds {
        simulate(seed, cx);
    }
}
