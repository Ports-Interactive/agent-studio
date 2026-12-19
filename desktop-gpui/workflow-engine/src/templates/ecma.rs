//! Coercions used by workflow-templates.ts. Both the template renderer and
//! the native executor see strings supplied by JSON, a browser or a CLI.
pub(super) const SPACE: &str = r"[\t-\r\p{Zs}\u{2028}\u{2029}\u{feff}]";

pub(crate) fn trim(text: &str) -> &str {
    // ECMAScript WhiteSpace + LineTerminator differ from Unicode White_Space.
    text.trim_matches(|c: char| c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace()))
}

pub(super) fn number(text: &str) -> Option<f64> {
    let text = trim(text);
    if text.is_empty() {
        return Some(0.0);
    }
    let bits = match text.as_bytes() {
        [b'0', b'b' | b'B', ..] => 1,
        [b'0', b'o' | b'O', ..] => 3,
        [b'0', b'x' | b'X', ..] => 4,
        _ => return text.parse::<f64>().ok().filter(|n| n.is_finite()),
    };
    let digits = &text[2..];
    if digits.is_empty() {
        return None;
    }
    // Number('0x…') rounds once to binary64. Keep the first 53 significant
    // bits, a guard bit and a sticky bit, including for values beyond u64.
    let mut significant = 0u64;
    let mut shift = 0;
    let mut sticky = false;
    for digit in digits.chars() {
        let value = digit.to_digit(1 << bits)?;
        for offset in (0..bits).rev() {
            let bit = (value >> offset) & 1;
            if significant < (1 << 53) {
                significant = (significant << 1) | u64::from(bit);
            } else {
                sticky |= bit != 0;
                shift += 1;
                if shift + 54 > f64::MAX_EXP {
                    return None;
                }
            }
        }
    }
    if significant < (1 << 53) {
        return Some(significant as f64);
    }
    let round_up = significant & 1 != 0 && (sticky || significant & 2 != 0);
    let rounded = (significant >> 1) + u64::from(round_up);
    let value = rounded as f64 * (2.0f64).powi(shift + 1);
    value.is_finite().then_some(value)
}

#[cfg(target_family = "wasm")]
pub(super) fn matches(input: &str, pattern: &str, ignore_case: bool) -> bool {
    use wasm_bindgen::prelude::*;
    // This is the existing browser operation, including its malformed-pattern
    // behavior. Viewers edit documents. The lease holder executes conditions.
    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_name = RegExp)]
        type Expression;
        #[wasm_bindgen(constructor, catch, js_class = RegExp)]
        fn new(pattern: &str, flags: &str) -> Result<Expression, JsValue>;
        #[wasm_bindgen(method, catch)]
        fn test(this: &Expression, left: &str) -> Result<bool, JsValue>;
    }
    Expression::new(pattern, if ignore_case { "iu" } else { "u" })
        .and_then(|expression| expression.test(input))
        .unwrap_or(false)
}

#[cfg(not(target_family = "wasm"))]
pub(super) fn matches(input: &str, pattern: &str, ignore_case: bool) -> bool {
    let flags = if ignore_case { "iu" } else { "u" };
    match regress::Regex::with_flags(pattern, flags) {
        Ok(expression) => expression.find(input).is_some(),
        Err(e) if e.text == "Regular expression is too deeply nested" => {
            let reduced = unnest(pattern);
            if let Some(pattern) = &reduced {
                match regress::Regex::with_flags(pattern, flags) {
                    Ok(expression) => return expression.find(input).is_some(),
                    Err(e) if e.text == "Regular expression is too deeply nested" => (),
                    Err(_) => return false,
                }
            }
            deep_match(input, reduced.as_deref().unwrap_or(pattern), flags)
        }
        Err(_) => false,
    }
}

/// Fold redundant group wrappers in generated expressions, including those
/// around lookarounds and backreferences. Only remove an anonymous child of
/// a sole enclosing group, for example (?:(?:...)). Keep all captures if
/// the pattern might use numbered references. Never touch named groups.
#[cfg(not(target_family = "wasm"))]
fn unnest(pattern: &str) -> Option<String> {
    let numeric = pattern
        .as_bytes()
        .windows(2)
        .any(|p| p[0] == b'\\' && p[1].is_ascii_digit());
    let mut groups = Vec::new();
    let mut child: Option<(usize, usize, usize)> = None;
    let mut removed = vec![false; pattern.len()];
    let mut chars = pattern.char_indices();
    let mut class = false;
    while let Some((i, ch)) = chars.next() {
        match ch {
            '\\' => {
                chars.next()?;
            }
            '[' => class = true,
            ']' => class = false,
            '(' if !class => {
                let size = if pattern[i..].starts_with("(?:") {
                    3
                } else if !pattern[i..].starts_with("(?") && !numeric {
                    1
                } else {
                    0
                };
                groups.push((i, size));
            }
            ')' if !class => {
                let (start, open) = groups.pop()?;
                if let Some((begin, size, end)) = child
                    && open != 0
                    && size != 0
                    && start + open == begin
                    && end + 1 == i
                {
                    removed[begin..begin + size].fill(true);
                    removed[end] = true;
                }
                child = Some((start, open, i));
            }
            _ => (),
        }
    }
    if !groups.is_empty() || class || !removed.contains(&true) {
        return None;
    }
    Some(
        pattern
            .char_indices()
            .filter_map(|(i, ch)| (!removed[i]).then_some(ch))
            .collect(),
    )
}

/// A generated condition can have thousands of nested parentheses. Regress
/// protects its recursive parser, so handle the ordinary, shared subset with
/// the iterative regex parser instead. Don't let that parser reinterpret JS
/// escapes, character classes, lookarounds or inline flag syntax as Rust.
#[cfg(not(target_family = "wasm"))]
fn deep_match(input: &str, pattern: &str, flags: &str) -> bool {
    let mut chars = pattern.chars().peekable();
    let mut translated = String::with_capacity(pattern.len());
    let mut quantifiable = false;
    while let Some(ch) = chars.next() {
        match ch {
            '(' => {
                translated.push_str("(?:");
                if chars.next_if_eq(&'?').is_some() && chars.next() != Some(':') {
                    return false;
                }
                quantifiable = false;
            }
            '?' | '*' | '+' if quantifiable => {
                translated.push(ch);
                if chars.next_if_eq(&'?').is_some() {
                    translated.push('?');
                }
                quantifiable = false;
            }
            '?' | '*' | '+' | '[' | ']' | '{' | '}' | '\\' => return false,
            '.' => {
                translated.push_str(r"[^\r\n\u{2028}\u{2029}]");
                quantifiable = true;
            }
            literal => {
                translated.push(literal);
                quantifiable = !matches!(literal, '^' | '$' | '|');
            }
        }
    }
    regex::RegexBuilder::new(&translated)
        .case_insensitive(flags.contains('i'))
        .nest_limit(u32::MAX)
        .size_limit(usize::MAX)
        .build()
        .is_ok_and(|regex| regex.is_match(input))
}
