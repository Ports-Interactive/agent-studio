//! Texts beside what 1.x's page makes of them: every element of Markdown, and code in many languages.
use super::{Draw, NOW, at};
use agent_studio_native::{
    model::Model,
    text::{Markdown, markdown},
};
use base64::Engine as _;
use gpui_kit::{App, IntoElement, ParentElement, SharedString, Styled, div, px};
use serde_json::{Value, json};

const PROSE: &str = include_str!("../../texts/prose.md");
const NESTED: &str = include_str!("../../texts/nested.md");
const TABLES: &str = include_str!("../../texts/tables.md");
const TONES: &str = include_str!("../../texts/tones.md");
/// What the files 1.x's page has of its fonts bring no letters for. Those files hold an alphabet
/// each, so that letters of two of them stand a hair further apart there than in the whole fonts
/// here: no word of the sample has both.
const LETTERS: &str = include_str!("../../texts/letters.md");
const LINKS: &str = include_str!("../../texts/links.md");
/// The icon every site of the links has.
const ICON: &[u8] = include_bytes!("../../../../src-tauri/icons/64x64.png");
const CODES: &str = include_str!("../../../src/text/highlight/cases.json");

/// A text at a place of the window.
struct Placed {
    id: SharedString,
    text: SharedString,
    left: f32,
    width: f32,
    tone: fn(Markdown) -> Markdown,
}

fn placed(id: impl Into<SharedString>, text: impl Into<SharedString>) -> Placed {
    Placed {
        id: id.into(),
        text: text.into(),
        left: 24.,
        width: 720.,
        tone: |text| text,
    }
}

/// The columns of code from sample `from` on, four of them in each.
fn codes(from: usize) -> Vec<Placed> {
    let cases: Vec<Value> = serde_json::from_str(CODES).expect("the samples of code");
    let fence = |at: usize| {
        let of = |name: &str| cases[at][name].as_str().unwrap_or_default().to_owned();
        format!("````{}\n{}\n````", of("language"), of("code"))
    };
    let column = |column: usize| {
        let text: Vec<_> = (0..4).map(|row| fence(from + column * 4 + row)).collect();
        Placed {
            left: 16. + column as f32 * 616.,
            width: 600.,
            ..placed(format!("column {column}"), text.join("\n\n"))
        }
    };
    (0..3).map(column).collect()
}

pub fn open(name: &str, cx: &mut App) -> Option<Draw> {
    let texts = match name {
        "links" => {
            let icon = base64::engine::general_purpose::STANDARD.encode(ICON);
            let icon = format!("data:image/png;base64,{icon}");
            let staged = Model::stage(json!({}), NOW, cx);
            staged.answers("site_icon", move |_| Ok(icon.clone().into()));
            vec![placed("links", LINKS)]
        }
        "prose" => vec![placed("prose", PROSE)],
        "nested" => vec![placed("nested", NESTED)],
        "tables" => vec![placed("tables", TABLES)],
        "letters" => vec![placed("letters", LETTERS)],
        "prose-narrow" | "nested-narrow" | "tables-narrow" => {
            let of = name.trim_end_matches("-narrow");
            let (_, text) = [("prose", PROSE), ("nested", NESTED), ("tables", TABLES)]
                .into_iter()
                .find(|(own, _)| *own == of)?;
            vec![Placed {
                width: 330.,
                ..placed(of.to_owned(), text)
            }]
        }
        "tones" => {
            let tone = |id: &'static str, left: f32, tone: fn(Markdown) -> Markdown| Placed {
                left,
                width: 360.,
                tone,
                ..placed(id, TONES)
            };
            vec![
                tone("answer", 24., |text| text),
                tone("comment", 408., Markdown::comment),
                tone("reasoning", 792., Markdown::reasoning),
            ]
        }
        "codes-1" => codes(0),
        "codes-2" => codes(12),
        "codes-3" => codes(24),
        _ => return None,
    };
    Some(Box::new(move |_, _| {
        let texts = texts.iter().map(|own| {
            let text = markdown(own.id.clone(), own.text.clone());
            at(own.left, 24.).w(px(own.width)).child((own.tone)(text))
        });
        div().size_full().children(texts).into_any_element()
    }))
}
