//! What a call was given, as its transcript sets it: a command after its prompt, in the colors of its
//! shell, or an input in those of JSON.
use crate::{
    look::Tokens,
    text::highlight,
    ui::{Code, Set, Words, code_leading, words},
    work::command::primary,
};
use gpui_kit::{Font, FontWeight, Hsla, Pixels, SharedString, StyledText, TextRun, Window, px};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

pub(super) fn shell_name(shell: Option<&str>) -> &'static str {
    match shell {
        Some("bash") => "Bash",
        Some("sh") => "Shell",
        Some("zsh") => "Zsh",
        Some("powershell") => "PowerShell",
        Some("cmd") => "Command Prompt",
        _ => "Command",
    }
}

pub(super) fn prompt(shell: Option<&str>) -> &'static str {
    match shell {
        Some("zsh") => "%",
        Some("powershell") => "PS>",
        Some("cmd") => ">",
        _ => "$",
    }
}

/// A command, apart from the lines a hook of the CLI put before it.
pub(super) struct Written {
    pub hooks: SharedString,
    pub code: Rc<Code>,
}

/// The lines a hook of the CLI put before a command, and the command.
pub(super) fn apart(command: &str) -> (&str, &str) {
    let first = primary(command).line;
    let mut at = 0;
    for line in command.split_inclusive('\n') {
        if line.trim() == first {
            return command.split_at(at);
        }
        at += line.len();
    }
    ("", command)
}

/// A command in the colors of its shell.
pub(super) fn written(command: &str, shell: Option<&str>) -> Written {
    let (hooks, body) = apart(command);
    let language = match shell {
        Some("powershell") => Some("powershell"),
        Some("cmd") => None,
        _ => Some("bash"),
    };
    let language = language.and_then(highlight::language);
    let paints = language.map(|language| highlight::runs(language, body));
    let code = Code::new(body.to_owned()).painted(paints.unwrap_or_default());
    Written {
        hooks: hooks.trim().to_owned().into(),
        code: Rc::new(code),
    }
}

/// What a call was given, worked out once for as long as it is the same text.
struct Given {
    text: SharedString,
    written: Rc<Written>,
}

thread_local! {
    static GIVEN: RefCell<HashMap<SharedString, Given>> = RefCell::default();
}

/// `make` of `text`, kept under `name` while it is the same.
pub(super) fn given(
    name: &SharedString,
    text: &SharedString,
    make: impl FnOnce() -> Written,
) -> Rc<Written> {
    GIVEN.with_borrow_mut(|given| {
        if let Some(known) = given.get(name).filter(|known| known.text == *text) {
            return known.written.clone();
        }
        // Closed calls take theirs along, a few at a time.
        if given.len() > 64 {
            given.clear();
        }
        let written = Rc::new(make());
        let kept = Given {
            text: text.clone(),
            written: written.clone(),
        };
        given.insert(name.clone(), kept);
        written
    })
}

/// How code is set in a result: 12px of the code font, its lines 1.6 times as high.
pub fn code_set(look: &Tokens) -> Set {
    let size = look.code_px(12.);
    Set {
        font: look.code.font(FontWeight(400.)),
        size,
        leading: code_leading(size, 1.6, look.scale),
        color: look.code_text,
        faint: look.text_faint,
        selection: look.selection,
        along: px(8.),
        left: px(12.),
        right: px(12.),
        numbers: Vec::new(),
        stays: None,
        head: [px(0.); 2],
        tabs: 4,
    }
}

/// The command after its prompt, wrapped in its box.
pub(super) fn command_text(written: &Written, shell: Option<&str>, look: &Tokens) -> Words {
    let set = code_set(look);
    let run = |length: usize, font: Font, color: Hsla| TextRun {
        len: length,
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let sign = prompt(shell);
    let code = written.code.text();
    let text = format!("{sign} {code}");
    // The prompt stands eight pixels before the command.
    let letter = 0.6;
    let spaced = look.code.spaced(8. / set.size.as_f32() - letter);
    let gap = Font {
        features: spaced,
        ..set.font.clone()
    };
    let mut runs = vec![
        run(sign.len(), set.font.clone(), look.accent_text),
        run(1, gap, look.text),
    ];
    let mut at = 0;
    for part in &written.code.paints {
        let color = crate::ui::syntax_color(part.paint.color, look).unwrap_or(look.text);
        let font = Font {
            style: match part.paint.italic && look.leans {
                true => gpui_kit::FontStyle::Italic,
                false => set.font.style,
            },
            ..set.font.clone()
        };
        runs.push(run(part.end - at, font, color));
        at = part.end;
    }
    if at < code.len() {
        runs.push(run(code.len() - at, set.font.clone(), look.text));
    }
    let styled = StyledText::new(text.clone()).with_runs(runs);
    words("command", text, styled).from(sign.len() + 1)
}

/// An input that is JSON, in its colors.
pub(super) fn json_code(input: &str) -> Written {
    let json = serde_json::from_str::<serde::de::IgnoredAny>(input).is_ok();
    let language = json.then(|| highlight::language("json")).flatten();
    let paints = language.map(|language| highlight::runs(language, input));
    let code = Code::new(input.to_owned()).painted(paints.unwrap_or_default());
    Written {
        hooks: SharedString::default(),
        code: Rc::new(code),
    }
}

/// How wide a letter of the code font is.
pub fn letter_width(set: &Set, window: &Window) -> Pixels {
    let system = window.text_system();
    let font = system.resolve_font(&set.font);
    system.ch_advance(font, set.size).unwrap_or(set.size * 0.6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_hook_put_before_a_command_stands_apart() {
        let hook = "node \"C:/Users/me/.codex/hooks/context.cjs\" --cwd 3f";
        let command = format!("{hook}\n\ngit status --short\ngit diff");
        let read = written(&command, Some("powershell"));
        assert_eq!(read.code.text(), "git status --short\ngit diff");
        assert_eq!(read.hooks, hook);
        let plain = written("npm test", None);
        assert_eq!(
            (plain.hooks.as_ref(), plain.code.text().as_ref()),
            ("", "npm test")
        );
    }
}
