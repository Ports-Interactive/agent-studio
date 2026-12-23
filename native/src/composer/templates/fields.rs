//! A template's text and the fields in it (src/lib/input-templates.ts): `{{topic}}` stands for what
//! the user fills in. It stays plain text: values are put in once, never read again.
use std::collections::BTreeMap;

const MALFORMED: &str = "Use field names of letters, numbers, spaces, underscores or hyphens.";
const UNCLOSED: &str = "Close each field with two braces, for example {{topic}}.";

/// A template's text taken apart, in order.
#[derive(Debug, PartialEq)]
enum Part<'a> {
    Text(&'a str),
    Field(&'a str),
}

/// The parts of `body`: a field is two braces around text that holds none.
fn parts(body: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut rest = body;
    let mut from = 0;
    while let Some(at) = rest[from..].find("{{").map(|at| from + at) {
        let within = &rest[at + 2..];
        let end = within.find(['{', '}']).unwrap_or(within.len());
        if within[end..].starts_with("}}") {
            parts.push(Part::Text(&rest[..at]));
            parts.push(Part::Field(within[..end].trim()));
            rest = &within[end + 2..];
            from = 0;
        } else {
            from = at + 1;
        }
    }
    parts.push(Part::Text(rest));
    parts
}

fn is_name(name: &str) -> bool {
    let mut letters = name.chars();
    letters.next().is_some_and(char::is_alphanumeric)
        && letters.all(|letter| letter.is_alphanumeric() || matches!(letter, ' ' | '_' | '-'))
}

/// The names of the fields of `body`, each once and in order, or what is wrong with one.
pub fn names(body: &str) -> Result<Vec<String>, &'static str> {
    let mut names: Vec<String> = Vec::new();
    let mut left = String::new();
    for part in parts(body) {
        match part {
            Part::Text(text) => left.push_str(text),
            Part::Field(name) if !is_name(name) => return Err(MALFORMED),
            Part::Field(name) if names.iter().any(|known| known == name) => {}
            Part::Field(name) => names.push(name.to_owned()),
        }
    }
    if left.contains("{{") || left.contains("}}") {
        return Err(UNCLOSED);
    }
    Ok(names)
}

/// `body` with its fields' `values`, nothing where one has none.
pub fn filled(body: &str, values: &BTreeMap<String, String>) -> Result<String, &'static str> {
    names(body)?;
    let written = parts(body).into_iter().map(|part| match part {
        Part::Text(text) => text,
        Part::Field(name) => values.get(name).map_or("", String::as_str),
    });
    Ok(written.collect())
}

/// What is wrong with a template of this name and text, or nothing.
pub fn wrong(name: &str, body: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        return Some("Enter a template name.");
    }
    if body.trim().is_empty() {
        return Some("Enter template text.");
    }
    names(body).err()
}

/// A draft with `text` after it, a line between them.
pub fn appended(draft: &str, text: &str) -> String {
    match draft.is_empty() || draft.ends_with("\n\n") {
        true => format!("{draft}{text}"),
        false => format!("{draft}\n\n{text}"),
    }
}

/// A name for another field of `body`: `input 1`, or the first number that is free.
pub fn another(body: &str) -> String {
    let taken = names(body).unwrap_or_default();
    let numbered = (1..).map(|number| format!("input {number}"));
    let mut free = numbered.filter(|name| !taken.contains(name));
    free.next().expect("numbers do not end")
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = "Review {{topic}} for {{audience}}. Revisit {{ topic }}.";

    fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        let owned = pairs
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()));
        owned.collect()
    }

    #[test]
    fn values_go_in_once_as_they_are_written() {
        assert_eq!(names(BODY).unwrap(), ["topic", "audience"]);
        let topic = "{{audience}} $& <script>alert(1)</script>\n第二行";
        let written = filled(BODY, &values(&[("topic", topic), ("audience", "team")]));
        assert_eq!(
            written.unwrap(),
            format!("Review {topic} for team. Revisit {topic}.")
        );
        assert!(names("Plain reusable prompt").unwrap().is_empty());
        assert_eq!(
            names("{{Título}} {{areas to check}}").unwrap(),
            ["Título", "areas to check"]
        );
        assert_eq!(filled("{{constructor}} {{b}}", &values(&[])).unwrap(), " ");
    }

    #[test]
    fn a_malformed_field_is_refused_and_none_is_too_long() {
        for body in ["{{unfinished", "{{}}", "{{path.to.value}}", "   ", "a }} b"] {
            assert!(wrong("Review", body).is_some(), "{body}");
        }
        assert_eq!(names("{{field"), Err(UNCLOSED));
        assert_eq!(names("{{a b!}}"), Err(MALFORMED));
        for body in [format!("{{{{{}}}}}", "a".repeat(61)), "x".repeat(30_001)] {
            assert_eq!(wrong("Review", &body), None);
        }
        assert!(wrong(" ", "Text").is_some());
        // Three braces leave the outer one as text.
        assert_eq!(names("{{{a}}").unwrap(), ["a"]);
    }

    #[test]
    fn a_draft_keeps_its_every_letter() {
        assert_eq!(
            appended("Existing draft  ", "Filled"),
            "Existing draft  \n\nFilled"
        );
        assert_eq!(appended("Draft\n\n", "Text"), "Draft\n\nText");
        assert_eq!(appended("", "Text"), "Text");
        let long = "x".repeat(100_000);
        assert_eq!(appended("draft", &long).len(), 100_007);
    }

    #[test]
    fn another_field_takes_the_first_free_number() {
        assert_eq!(another("Explain "), "input 1");
        assert_eq!(another("{{input 1}} {{input 3}}"), "input 2");
        assert_eq!(another("{{broken"), "input 1");
    }
}
