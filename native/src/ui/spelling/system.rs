//! The dictionaries of Windows, in the languages it is used in.
use super::{Answer, Ask};
use futures::{
    StreamExt as _,
    channel::mpsc::{UnboundedReceiver, UnboundedSender},
    executor::block_on,
};
use gpui_kit::SharedString;
use windows::{
    Win32::{
        Foundation::S_OK,
        Globalization::{ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, IEnumString,
        },
    },
    core::{HSTRING, PWSTR},
};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

/// How many words a menu offers for a wrong one, as a browser's.
const OFFERED: usize = 5;

/// Answers what is asked from a thread of its own, for as long as something may ask. Where it cannot be
/// started, no word is underlined.
pub fn answer(mut asked: UnboundedReceiver<Ask>, answers: UnboundedSender<Answer>) {
    let thread = std::thread::Builder::new().name("spelling".into());
    let _ = thread.spawn(move || {
        // Opened with the first word: a window nothing is written in needs none.
        let mut dictionaries = None;
        while let Some(ask) = block_on(asked.next()) {
            let dictionaries = dictionaries.get_or_insert_with(Dictionaries::open);
            match ask {
                Ask::Words(words) => {
                    let looked = words.into_iter().map(|word| {
                        let guesses = dictionaries.guesses(&word);
                        (word, guesses)
                    });
                    if answers.unbounded_send(looked.collect()).is_err() {
                        return;
                    }
                }
                Ask::Learn(word) => dictionaries.learn(&word),
            }
        }
    });
}

/// The languages Windows is used in, as its settings list them.
fn languages() -> Vec<String> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let listed = user
        .open_subkey(r"Control Panel\International\User Profile")
        .and_then(|profile| profile.get_value::<Vec<String>, _>("Languages"));
    match listed {
        Ok(listed) if !listed.is_empty() => listed,
        _ => sys_locale::get_locales().collect(),
    }
}

/// One of each language that has any.
pub struct Dictionaries(Vec<ISpellChecker>);

impl Dictionaries {
    pub fn open() -> Self {
        Self::of(languages())
    }

    pub fn of(languages: Vec<String>) -> Self {
        // SAFETY: COM runs on this thread for as long as it does, and what it hands out stays on it.
        let factory: windows::core::Result<ISpellCheckerFactory> = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)
        };
        let Ok(factory) = factory else {
            return Self(Vec::new());
        };
        let opened = languages.into_iter().filter_map(|language| {
            let language = HSTRING::from(language);
            // SAFETY: as above.
            unsafe {
                let has = factory.IsSupported(&language).ok()?.as_bool();
                has.then(|| factory.CreateSpellChecker(&language).ok())?
            }
        });
        Self(opened.collect())
    }

    /// What a wrong word may have been meant to be, or nothing where some language knows it.
    pub fn guesses(&self, word: &str) -> Option<Vec<SharedString>> {
        let word = HSTRING::from(word);
        if self.0.is_empty() || !self.0.iter().all(|own| is_wrong(own, &word)) {
            return None;
        }
        // The likeliest of each language come first.
        let of_each: Vec<Vec<String>> = self.0.iter().map(|own| suggested(own, &word)).collect();
        let most = of_each.iter().map(Vec::len).max().unwrap_or_default();
        let mut guesses: Vec<SharedString> = Vec::new();
        for guess in (0..most).flat_map(|at| of_each.iter().filter_map(move |own| own.get(at))) {
            let is_new = guesses.iter().all(|known| known.as_ref() != guess.as_str());
            if guesses.len() < OFFERED && is_new {
                guesses.push(guess.clone().into());
            }
        }
        Some(guesses)
    }

    /// Takes `word` for a right one from now on, in every program, as the user asked.
    pub fn learn(&self, word: &str) {
        let word = HSTRING::from(word);
        for own in &self.0 {
            // SAFETY: as in `open`.
            let _ = unsafe { own.Add(&word) };
        }
    }
}

fn is_wrong(own: &ISpellChecker, word: &HSTRING) -> bool {
    // SAFETY: as in `open`.
    unsafe {
        let Ok(errors) = own.Check(word) else {
            return false;
        };
        let mut error = None;
        errors.Next(&mut error) == S_OK && error.is_some()
    }
}

fn suggested(own: &ISpellChecker, word: &HSTRING) -> Vec<String> {
    // SAFETY: as in `open`.
    let offers = unsafe { own.Suggest(word) };
    offers.map(texts).unwrap_or_default()
}

/// The texts of `list`, which are freed as they are read.
fn texts(list: IEnumString) -> Vec<String> {
    let mut texts = Vec::new();
    loop {
        let mut next = [PWSTR::null()];
        // SAFETY: each text is this call's to read and to free, once.
        unsafe {
            if list.Next(&mut next, None) != S_OK || next[0].is_null() {
                return texts;
            }
            texts.extend(next[0].to_string());
            CoTaskMemFree(Some(next[0].as_ptr().cast_const().cast()));
        }
    }
}
