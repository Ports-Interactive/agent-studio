use super::output;
use studio_screens::{Chunk, Log, Stream};

#[test]
fn incremental_log_keeps_every_line_and_highlights_redraws() {
    let mut log = Log::default();
    let mut document = output::Document::default();
    let mut sync = |stream: Stream, text: &str| {
        log.push(Chunk {
            stream,
            text: text.to_string(),
        });
        if let Some(update) = log.take_update() {
            document.apply(update);
        }
        assert_eq!(document.text(), log.text());
        assert_eq!(
            document.errors().replace('\n', ""),
            log.chunks()
                .filter(|part| part.stream == Stream::Stderr)
                .map(|part| part.text.replace('\n', ""))
                .collect::<String>()
        );
    };
    sync(Stream::Stdout, &"αβ\n".repeat(32));
    sync(Stream::Stderr, &"\n".repeat(97));
    sync(Stream::Stdout, "12%");
    sync(Stream::Stderr, "updating 🗂️\r");
    sync(Stream::Stdout, "\r23%");
    sync(Stream::Stderr, "again\n");
    sync(Stream::Stderr, &"large diagnostic\n".repeat(512));
    sync(Stream::Stdout, "\r100%\n");
    sync(Stream::Stdout, &"plain\n".repeat(1047));
    sync(Stream::Stderr, "\x1b[31mfin\x1b[0m\n");
}

#[test]
fn timestamp_without_a_zone_is_preserved() {
    assert_eq!(output::local_time("unknown"), "unknown");
}

#[test]
fn menu_keyboard_skips_headings_separators_selected_group_and_other_places() {
    use super::menu::{Action, Menu};
    use serde_json::json;
    use studio_screens::{Computer, Effect, Kind, Library};
    let id = |n: u32| format!("{n:08x}-0000-4000-8000-000000000000");
    let mut computer = Computer::new("host", "Desktop", id(1));
    computer.places.push(id(2));
    let mut model = Library::default();
    model.set_computers(vec![computer]).unwrap();
    model.refresh();
    let ticket = model
        .effects()
        .into_iter()
        .find_map(|e| match e {
            Effect::Request { ticket, .. } => Some(ticket),
            _ => None,
        })
        .unwrap();
    assert!(model.complete(
        ticket,
        Ok(json!({
            "groups":[
                {"id":id(3),"environmentId":id(1),"name":"Desktop","createdAt":""},
                {"id":id(4),"environmentId":id(1),"name":"Tools","createdAt":"","parent":id(3)},
                {"id":id(5),"environmentId":id(2),"name":"WSL","createdAt":""}
            ],
            "screens":[{"id":id(6),"environmentId":id(1),"group":id(3),"project":"","folder":"",
                "conversationId":id(7),"description":"","commands":0,"revision":1,"title":"Test",
                "createdAt":"","updatedAt":""}]
        })),
        100
    ));
    let rows = model.tree("");
    let row = rows.iter().find(|r| r.kind == Kind::Screen).unwrap();
    let choices = Menu::choices(row, &model);
    let mut i = Menu::next(&choices, 0, "home").unwrap();
    let first = i;
    let mut found = Vec::new();
    for _ in 0..choices.len() {
        found.push(choices[i].action.clone());
        i = Menu::next(&choices, i, "down").unwrap();
        if i == first {
            break;
        }
    }
    assert_eq!(
        found,
        [
            Action::Move(None),
            Action::Move(Some(id(4))),
            Action::New,
            Action::Chat,
            Action::Jobs,
            Action::Delete
        ]
    );
    assert_eq!(
        Menu::next(&choices, first, "up"),
        Menu::next(&choices, first, "end")
    );
    assert!(Menu::next(&[], 0, "down").is_none());
    let parent = rows.iter().find(|r| r.id == id(3)).unwrap();
    let commands = Menu::choices(parent, &model);
    assert!(
        commands
            .iter()
            .all(|c| !matches!(c.action, Action::Move(Some(_))))
    );
}
