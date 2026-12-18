use super::*;
use studio_screens::{Chunk, Drag, Gesture, Job, Log, Pointer, Stream};

fn job(n: u32, state: &str) -> Value {
    json!({"id":id(n),"label":format!("Job {n}"),"keep":true,"state":state,"startedAt":"1970-01-01T00:00:01.000Z","bytes":0})
}

#[test]
fn output_updates_keep_verified_byte_offsets_through_interleaved_progress_and_escapes() {
    use Stream::*;
    let events = [
        (Stdout, "Vídeo 🧩\nfirst 0%"),
        (Stderr, "⚠ started"),
        (Stdout, "\rfirst 1%"),
        (Stderr, "\rwarning\n"),
        (Stdout, "\r"),
        (Stderr, "\u{1b}[33msecond\u{1b}[0m\n"),
        (Stdout, "first 2%\r\n"),
        (Stdout, "last\n"),
        (Stderr, "silent\u{1b}]"),
        (Stdout, "final line"),
        (Stderr, "title\u{7}"),
        (Stderr, "\rreset\n"),
    ];
    for batch in 1..=events.len() {
        let mut log = Log::default();
        let mut result = String::new();
        let mut streams = Vec::new();
        for slice in events.chunks(batch) {
            for &(stream, text) in slice {
                log.push(Chunk {
                    stream,
                    text: text.into(),
                });
            }
            if let Some(update) = log.take_update() {
                assert!(result.is_char_boundary(update.after));
                result.truncate(update.after);
                streams.truncate(update.after);
                for (stream, text) in update.chunks() {
                    streams.extend(std::iter::repeat_n(stream, text.len()));
                    result.push_str(text);
                }
            }
            assert!(log.take_update().is_none());
            assert_eq!(result, log.text());
            assert_eq!(
                streams,
                log.chunks()
                    .flat_map(|c| std::iter::repeat_n(c.stream, c.text.len()))
                    .collect::<Vec<_>>()
            );
        }
        assert_eq!(
            result,
            "Vídeo 🧩\nwarning\nsecond\nfirst 2%\nlast\nfinal linereset\n"
        );
    }
}

#[test]
fn appending_one_byte_after_a_large_log_never_replays_unchanged_text() {
    let mut app = panel();
    let text = "line\n".repeat(200_000);
    let (initial, _, _) = take(&mut app);
    app.complete(initial, Ok(output(51, "running", 2_000_000, &text)), 500);
    let update = app.take_output_update().unwrap();
    assert_eq!(update.after, 0);
    assert_eq!(update.chunks().next().unwrap().1.len(), text.len());
    let (next, _, _) = take(&mut app);
    app.complete(next, Ok(output(51, "done", 2_000_100, "x")), 600);
    let update = app.take_output_update().unwrap();
    assert_eq!(update.after, text.len());
    assert_eq!(update.chunks().collect::<Vec<_>>(), [(Stream::Stdout, "x")]);
    app.close_jobs();
    assert!(app.take_output_update().is_none());
}

fn panel() -> Library {
    let mut app = loaded();
    app.show_jobs("desktop", &id(107)).unwrap();
    let (ticket, environment, wire) = take(&mut app);
    assert_eq!(environment, WSL);
    assert_eq!(wire, json!({"op":"jobs","id":id(107)}));
    app.complete(
        ticket,
        Ok(json!({"jobs":[job(51,"running"),job(52,"done")]})),
        100,
    );
    assert_eq!(app.jobs().unwrap().selected, Some(id(51)));
    assert_eq!(
        app.shelf("desktop")
            .unwrap()
            .screen(&id(107))
            .unwrap()
            .running,
        1
    );
    app
}

fn output(n: u32, state: &str, next: u64, text: &str) -> Value {
    let mut result = job(n, state);
    result["bytes"] = json!(next);
    let chunks = if text.is_empty() {
        json!([])
    } else {
        json!([{"stream":"stdout","text":text}])
    };
    json!({"job":result,"chunks":chunks,"next":next})
}

#[test]
fn follows_cursors_without_consuming_the_pages_transient_job_and_stops_on_close() {
    let mut app = panel();
    assert_eq!(app.next_wake(), Some(2100));
    let (initial, _, wire) = take(&mut app);
    assert_eq!(
        wire,
        json!({"op":"output","id":id(107),"job":id(51),"after":0,"wait":false,"peek":true})
    );
    app.complete(initial, Ok(output(51, "running", 0, "")), 200);
    let (wait, _, wire) = take(&mut app);
    assert_eq!(wire["wait"], true);
    app.complete(wait, Ok(output(51, "running", 0, "")), 210);
    assert!(requests(&mut app).is_empty());
    assert_eq!(app.next_wake(), Some(335));
    app.tick(334);
    assert!(requests(&mut app).is_empty());
    app.tick(335);
    let (ticket, _, _) = take(&mut app);
    app.complete(ticket, Ok(output(51, "running", 21, "hello\n")), 400);
    let (ticket, _, wire) = take(&mut app);
    assert_eq!(wire["after"], 21);
    app.distance_from_end(24.);
    app.complete(ticket, Ok(output(51, "done", 45, "world")), 500);
    let jobs = app.jobs().unwrap();
    assert_eq!(jobs.output.text(), "hello\nworld");
    assert_eq!(jobs.cursor(), 45);
    assert!(!jobs.follows_end());
    assert_eq!(jobs.running(), 0);
    assert_eq!(
        app.shelf("desktop")
            .unwrap()
            .screen(&id(107))
            .unwrap()
            .running,
        0
    );
    assert!(requests(&mut app).is_empty());
    app.tick(2100);
    let (list, _, _) = take(&mut app);
    app.close_jobs();
    assert!(!app.complete(list, Ok(json!({"jobs":[]})), 2110));
    assert!(app.next_wake().is_none());
    assert!(requests(&mut app).is_empty());
}

#[test]
fn switching_jobs_suspending_and_reconnecting_retires_only_visible_reads() {
    let mut app = panel();
    let (old, _, _) = take(&mut app);
    app.select_job(&id(52)).unwrap();
    let (new, _, _) = take(&mut app);
    assert!(!app.complete(old, Ok(output(51, "running", 40, "stale")), 100));
    app.complete(new, Ok(output(52, "done", 45, "finished")), 110);
    assert_eq!(app.jobs().unwrap().output.text(), "finished");
    app.select_job(&id(51)).unwrap();
    let (read, _, _) = take(&mut app);
    app.complete(read, Ok(output(51, "running", 44, "current")), 120);
    let (waiting, _, _) = take(&mut app);
    app.suspend(true);
    assert!(!app.complete(waiting, Ok(output(51, "running", 45, "stale")), 130));
    assert_eq!(app.next_wake(), None);
    app.suspend(false);
    let (refresh, _, _) = take(&mut app);
    app.complete(refresh, Ok(json!({"jobs":[job(51,"running")]})), 200);
    let (resume, _, wire) = take(&mut app);
    assert_eq!(wire["after"], 44);
    let mut offline = desk();
    offline.online = false;
    app.set_computers(vec![offline]).unwrap();
    assert!(!app.complete(resume, Ok(output(51, "done", 46, "stale")), 240));
    assert!(!app.jobs().unwrap().online);
    assert!(app.stop(&id(51)).is_err());
    app.set_computers(vec![desk()]).unwrap();
    let (refresh, _, _) = take(&mut app);
    app.complete(refresh, Ok(json!({"jobs":[job(51,"done")]})), 250);
    let (last, _, wire) = take(&mut app);
    assert_eq!(wire["after"], 44);
    app.complete(last, Ok(output(51, "done", 48, " text")), 260);
    assert_eq!(app.jobs().unwrap().output.text(), "current text");
}

#[test]
fn stopping_and_removing_a_job_does_not_resurrect_it_from_an_old_list() {
    let mut app = panel();
    let (read, _, _) = take(&mut app);
    app.tick(2100);
    let (stale, _, _) = take(&mut app);
    assert!(app.forget(&id(51)).is_err());
    assert!(app.stop(&id(52)).is_err());
    app.stop(&id(51)).unwrap();
    assert!(app.stop(&id(51)).is_err());
    let (stop, _, request) = take(&mut app);
    assert_eq!(request, json!({"op":"stop","id":id(107),"job":id(51)}));
    app.complete(stop, Ok(job(51, "stopped")), 2200);
    assert!(!app.complete(stale, Ok(json!({"jobs":[job(51,"running")]})), 2250));
    app.complete(read, Ok(output(51, "running", 100, "last")), 2300);
    assert_eq!(app.jobs().unwrap().shown().unwrap().outcome(), "Stopped");
    let (final_read, _, request) = take(&mut app);
    assert_eq!(request["wait"], false);
    app.forget(&id(51)).unwrap();
    let (forget, _, wire) = take(&mut app);
    assert_eq!(wire["op"], "forget");
    app.complete(forget, Ok(json!({})), 2400);
    assert!(!app.complete(final_read, Ok(output(51, "stopped", 101, "old")), 2500));
    let (next, _, request) = take(&mut app);
    assert_eq!(request["job"], id(52));
    app.complete(next, Ok(output(52, "done", 8, "next")), 2600);
    assert_eq!(app.jobs().unwrap().output.text(), "next");
}

#[test]
fn start_is_typed_and_rejections_preserve_previously_read_output() {
    let mut app = panel();
    let (read, _, _) = take(&mut app);
    app.complete(read, Ok(output(51, "done", 15, "previous")), 110);
    assert!(app.start_action("!bad", Default::default(), true).is_err());
    app.start_action("compile", Default::default(), true)
        .unwrap();
    let (start, _, wire) = take(&mut app);
    assert_eq!(
        wire,
        json!({"op":"start","action":"compile","id":id(107),"params":{},"keep":true})
    );
    app.complete(start, Err("Error: Missing argument".into()), 125);
    assert_eq!(
        app.jobs().unwrap().list_error.as_deref(),
        Some("Missing argument")
    );
    assert_eq!(app.jobs().unwrap().output.text(), "previous");
    app.start_action("compile", Default::default(), true)
        .unwrap();
    let (start, _, _) = take(&mut app);
    app.complete(start, Ok(job(53, "running")), 140);
    let (read, _, _) = take(&mut app);
    app.complete(read, Ok(output(53, "running", 30, "first")), 180);
    let (late, _, _) = take(&mut app);
    app.complete(late, Ok(output(53, "running", 12, "duplicate")), 230);
    assert!(app.jobs().unwrap().output_error.is_some());
    assert_eq!(app.jobs().unwrap().output.text(), "first");
    assert_eq!(app.jobs().unwrap().cursor(), 30);
}

#[test]
fn terminal_view_handles_split_control_sequences_unicode_and_each_stream_independently() {
    let mut log = Log::default();
    for (stream, text) in [
        (Stream::Stdout, "header\r\n\u{1b}[4"),
        (Stream::Stdout, "1m10%\u{1b}[0m\r"),
        (Stream::Stderr, "warning\n"),
        (Stream::Stdout, "20%\rcomplete 世界\r"),
        (Stream::Stdout, "\n\u{1b}]title"),
        (Stream::Stdout, "\u{7}one\u{1b}]x\u{1b}"),
        (Stream::Stdout, "\\two"),
    ] {
        log.push(Chunk {
            stream,
            text: text.to_owned(),
        });
    }
    assert_eq!(log.text(), "header\nwarning\ncomplete 世界\nonetwo");
    assert_eq!(log.chunks().count(), 3);
    assert_eq!(log.chunks().nth(1).unwrap().stream, Stream::Stderr);
    let huge = "f".repeat(1_000_001);
    log.push(Chunk {
        stream: Stream::Stdout,
        text: huge.clone(),
    });
    assert!(log.text().ends_with(&huge));
}

#[test]
fn job_labels_and_clocks_preserve_duration_exit_status_and_parameters() {
    let mut value = job(100, "running");
    value["params"] = json!({"name":"release","priority":2});
    let running: Job = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(running.duration(1000), "0s");
    assert_eq!(running.duration(69_500), "1m 8s");
    assert_eq!(running.duration(3_664_000), "1h 1m");
    assert_eq!(running.arguments(), "name=release priority=2");
    value["state"] = json!("done");
    value["durationMs"] = json!(4000);
    value["exitCode"] = json!(3);
    let done: Job = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(done.duration(1000), "4s");
    assert!(done.failed());
    assert_eq!(done.outcome(), "Exit 3");
    value["timedOut"] = json!(true);
    assert_eq!(
        serde_json::from_value::<Job>(value).unwrap().outcome(),
        "Timed out"
    );
}

#[test]
fn desktop_pen_and_touch_keep_drag_and_long_press_distinct_from_scrolling() {
    let begin = |pointer| Drag::begin("desk", Item::Group(id(1)), pointer, [0., 0.], 100);
    let mut mouse = begin(Pointer::Mouse);
    assert_eq!(mouse.moved([3., 3.]), Gesture::Pending);
    assert_eq!(mouse.finish(false), Gesture::Click);
    let mut pen = begin(Pointer::Pen);
    assert_eq!(pen.moved([3., 4.]), Gesture::Dragging);
    assert_eq!(pen.moved([0., 220.]), Gesture::Dragging);
    assert_eq!(pen.scroll(0., 200., 50), 45.);
    assert_eq!(pen.finish(true), Gesture::Drop);
    let mut touch = begin(Pointer::Touch);
    touch.moved([8., 0.]);
    assert_eq!(touch.tick(599), Gesture::Pending);
    assert_eq!(touch.tick(600), Gesture::Menu);
    assert_eq!(touch.finish(true), Gesture::Cancelled);
    let mut scroll = begin(Pointer::Touch);
    assert_eq!(scroll.moved([9., 0.]), Gesture::Cancelled);
    assert_eq!(scroll.tick(999), Gesture::Cancelled);
    assert_eq!(scroll.scroll(0., 100., 50), 0.);
}
