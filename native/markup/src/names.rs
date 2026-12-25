//! Names of tags, classes and attributes as numbers, which selectors compare. There are as many as
//! the stylesheet and the window's code write, so none is ever let go of.
use rustc_hash::FxHashMap;
use std::cell::RefCell;

#[derive(Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Name(u32);

#[derive(Default)]
struct Names {
    numbers: FxHashMap<&'static str, u32>,
    texts: Vec<&'static str>,
}

thread_local!(static NAMES: RefCell<Names> = RefCell::default());

impl Name {
    pub fn of(text: &str) -> Self {
        NAMES.with_borrow_mut(|names| {
            if let Some(number) = names.numbers.get(text) {
                return Self(*number);
            }
            let text: &'static str = Box::leak(text.to_owned().into_boxed_str());
            let number = names.texts.len() as u32;
            names.texts.push(text);
            names.numbers.insert(text, number);
            Self(number)
        })
    }

    pub fn text(self) -> &'static str {
        NAMES.with_borrow(|names| names.texts[self.0 as usize])
    }
}

impl std::fmt::Debug for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.text())
    }
}
