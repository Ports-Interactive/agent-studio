//! Font names on disk match 1.x. GPUI receives the actual name inside the
//! selected face. The browser only downloads the selected families.
use super::settings::{Role, Settings};
use super::*;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};
#[cfg(target_family = "wasm")]
use wasm_bindgen::prelude::*;

#[cfg(any(target_family = "wasm", test))]
mod browser;
pub(crate) mod frame;

struct Family {
    key: &'static str,
    display: &'static str,
    internal: &'static str,
    mono: bool,
    names: &'static [&'static str],
    #[cfg(not(target_family = "wasm"))]
    files: &'static [&'static [u8]],
}
macro_rules! family {
    ($key:literal, $name:literal, $internal:expr, $mono:literal, $($file:literal),+) => {
        Family {
            key:$key,
            display:$name,
            internal:$internal,
            mono:$mono,
            names:&[$($file),+],
            #[cfg(not(target_family="wasm"))]
            files:&[$(include_bytes!(concat!("../../assets/fonts/",$file))),+],
        }
    };
}
static FAMILIES: [Family; 6] = [
    family!(
        "Inter Variable",
        "Inter",
        "Inter",
        false,
        "inter.ttf",
        "inter-italic.ttf"
    ),
    family!(
        "Atkinson Hyperlegible Next Variable",
        "Atkinson Hyperlegible",
        "Atkinson Hyperlegible Next",
        false,
        "atkinson-hyperlegible-next.ttf",
        "atkinson-hyperlegible-next-italic.ttf"
    ),
    family!(
        "OpenDyslexic",
        "OpenDyslexic",
        "OpenDyslexic",
        false,
        "opendyslexic.otf",
        "opendyslexic-bold.otf",
        "opendyslexic-italic.otf",
        "opendyslexic-bold-italic.otf"
    ),
    family!(
        "Source Serif 4 Variable",
        "Source Serif",
        // DirectWrite includes the STAT optical-size name for this
        // bundled file. Its unqualified name silently selects fallback.
        if cfg!(windows) {
            "Source Serif 4 14pt"
        } else {
            "Source Serif 4"
        },
        false,
        "source-serif-4.ttf",
        "source-serif-4-italic.ttf"
    ),
    family!(
        "JetBrains Mono Variable",
        "JetBrains Mono",
        "JetBrains Mono",
        true,
        "jetbrains-mono.ttf",
        "jetbrains-mono-italic.ttf"
    ),
    family!(
        "Fira Code Variable",
        "Fira Code",
        "Fira Code Light",
        true,
        "fira-code.ttf"
    ),
];

fn family(key: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|f| f.key == key)
}

pub(super) fn name(key: &str, role: Role) -> &str {
    match key {
        "" => match role {
            Role::Interface => SANS,
            Role::Chat => "Same as interface",
            Role::Code => MONO,
        },
        "system" => "System",
        "serif" => "System serif",
        _ => family(key).map_or(key, |f| f.display),
    }
}

#[derive(Default)]
pub(super) struct Book {
    pub dirty: bool,
    installed: BTreeMap<String, bool>,
    #[cfg(target_family = "wasm")]
    measured: Option<BTreeMap<String, bool>>,
    #[cfg(target_family = "wasm")]
    measuring: bool,
    pub listing: bool,
    pub listed: bool,
    loaded: BTreeSet<String>,
    pending: BTreeSet<String>,
    failed: BTreeSet<String>,
}
impl Book {
    pub(super) fn installed_count(&self) -> usize {
        self.installed.len()
    }
    pub fn options(&self, role: Role, selected: &str) -> Vec<crate::controls::Choice> {
        use crate::controls::Choice;
        let mut choices = self.choices(role);
        if !choices.iter().any(|(id, _)| *id == selected) {
            choices.push((selected, name(selected, role)));
        }
        choices
            .into_iter()
            .map(|(id, label)| {
                let mut choice = Choice::new(id.to_owned(), label.to_owned());
                if id.is_empty() {
                    choice.font = match role {
                        Role::Interface => Some(SANS.into()),
                        Role::Chat => None,
                        Role::Code => Some(MONO.into()),
                    };
                } else {
                    choice.font = self.resolve(id, role);
                }
                choice
            })
            .collect()
    }
    pub fn choices(&self, role: Role) -> Vec<(&str, &str)> {
        let code = role == Role::Code;
        let mut options = vec![("", name("", role)), ("system", "System")];
        if !code {
            options.push(("serif", "System serif"));
        }
        options.extend(
            FAMILIES
                .iter()
                .filter(|f| f.mono == code)
                .map(|f| (f.key, f.display)),
        );
        let mut listed: BTreeSet<String> = options
            .iter()
            .flat_map(|(k, n)| [k.to_lowercase(), n.to_lowercase()])
            .collect();
        let available = self.installed.iter();
        #[cfg(target_family = "wasm")]
        let available = available.chain(self.measured.iter().flatten());
        let extras: BTreeMap<_, _> = available
            .filter_map(|(f, &mono)| {
                let key = f.to_lowercase();
                if (mono || !code) && listed.insert(key.clone()) {
                    Some((key, (f.as_str(), f.as_str())))
                } else {
                    None
                }
            })
            .collect();
        options.extend(extras.into_values());
        options
    }
    fn system(&self, key: &str, role: Role) -> &'static str {
        if cfg!(target_family = "wasm") {
            // CSS aliases work on platforms without queryLocalFonts too.
            return if key == "serif" && role != Role::Code {
                "serif"
            } else {
                "system"
            };
        }
        let candidates: &[&str] = if role == Role::Code {
            &[
                "Cascadia Code",
                "SF Mono",
                "Menlo",
                "Consolas",
                "Liberation Mono",
                "DejaVu Sans Mono",
            ]
        } else if key == "serif" {
            &[
                "Iowan Old Style",
                "Georgia",
                "Cambria",
                "Times New Roman",
                "Liberation Serif",
                "DejaVu Serif",
            ]
        } else {
            return ".SystemUIFont";
        };
        candidates
            .iter()
            .copied()
            .find(|font| self.installed.contains_key(*font))
            .unwrap_or(if role == Role::Code {
                "Consolas"
            } else {
                "Georgia"
            })
    }
    fn source<'a>(&'a self, key: &'a str, role: Role) -> Option<&'a str> {
        match key {
            "" => None,
            "system" | "serif" => Some(self.system(key, role)),
            _ if family(key).is_some() || self.installed.contains_key(key) => Some(key),
            #[cfg(target_family = "wasm")]
            _ if self
                .measured
                .as_ref()
                .and_then(|catalog| catalog.get(key))
                .is_some_and(|mono| *mono || role != Role::Code) =>
            {
                Some(key)
            }
            _ if cfg!(not(target_family = "wasm")) && !self.listed => Some(key),
            _ => None,
        }
    }
    pub fn status(&self, key: &str, role: Role) -> Option<&'static str> {
        if key.is_empty() {
            return None;
        }
        let Some(source) = self.source(key, role) else {
            #[cfg(target_family = "wasm")]
            if self.measuring {
                return Some("Loading…");
            }
            return Some("Unavailable");
        };
        if self.pending.contains(source) {
            return Some("Loading…");
        }
        if self.failed.contains(source) {
            return Some("Unavailable");
        }
        None
    }
    fn resolve(&self, key: &str, role: Role) -> Option<SharedString> {
        let source = self.source(key, role)?;
        #[cfg(target_family = "wasm")]
        if let Some(alias) = self.browser_alias(source, role) {
            return Some(alias.into());
        }
        if let Some(f) = family(source) {
            self.loaded.contains(source).then(|| f.internal.into())
        } else {
            (cfg!(not(target_family = "wasm")) || self.loaded.contains(source))
                .then(|| source.to_owned().into())
        }
    }
    /// Limited to the isolated QA probe. Verify actual resolution rather
    /// than registration alone without returning the device's font names.
    pub(super) fn resolves(&self, key: &str, role: Role, cx: &App) -> bool {
        let Some(family) = self.resolve(key, role) else {
            return false;
        };
        let text = cx.text_system();
        let id = text.resolve_font(&gpui::font(family.clone()));
        text.get_font_for_id(id)
            .is_some_and(|face| face.family == family)
    }
    pub fn resolve_all(&self, s: &Settings) -> [SharedString; 3] {
        let [interface, chat, code] = &s.fonts;
        let ui = self
            .resolve(interface, Role::Interface)
            .unwrap_or_else(|| SANS.into());
        let message = self.resolve(chat, Role::Chat).unwrap_or_else(|| ui.clone());
        let mono = self
            .resolve(code, Role::Code)
            .unwrap_or_else(|| MONO.into());
        [ui, message, mono]
    }
    pub fn retry(&mut self, key: &str, role: Role) {
        if let Some(source) = self.source(key, role).map(str::to_owned) {
            self.failed.remove(&source);
        }
    }
    pub fn ensure(&mut self, s: &Settings, cx: &Context<Studio>) {
        for role in Role::ALL {
            let key = &s.fonts[role as usize];
            let Some(source) = self.source(key, role) else {
                #[cfg(target_family = "wasm")]
                if !key.is_empty() {
                    // Re-resolve a saved CSS family after reload. Never
                    // request permission or device files automatically.
                    self.request_measured(cx);
                }
                continue;
            };
            #[cfg(target_family = "wasm")]
            if self.browser_alias(source, role).is_some() {
                continue;
            }
            if self.loaded.contains(source)
                || self.failed.contains(source)
                || self.pending.contains(source)
            {
                continue;
            }
            if cfg!(not(target_family = "wasm")) && family(source).is_none() {
                continue;
            }
            let source = source.to_owned();
            self.pending.insert(source.clone());
            let text = cx.text_system().clone();
            cx.spawn(async move |weak, cx| {
                #[cfg(not(target_family = "wasm"))]
                let loaded = {
                    let f = family(&source).unwrap();
                    cx.background_executor()
                        .spawn(async move {
                            text.add_fonts(f.files.iter().copied().map(Cow::Borrowed).collect())
                                .is_ok()
                        })
                        .await
                };
                #[cfg(target_family = "wasm")]
                let loaded = match bytes(&source).await {
                    Ok(fonts) => text.add_fonts(fonts).is_ok(),
                    Err(_) => false,
                };
                let _ = weak.update(cx, |studio, cx| {
                    let book = &mut studio.look.fonts;
                    book.dirty = true;
                    book.pending.remove(&source);
                    if loaded {
                        book.loaded.insert(source);
                    } else {
                        book.failed.insert(source);
                    }
                    studio.refresh_appearance(cx);
                });
            })
            .detach();
        }
    }

    /// Desktop enumerates lazily, off the window thread. Web only requests
    /// local fonts in direct response to the device-font button.
    pub fn list(&mut self, cx: &Context<Studio>) {
        if self.listed || self.listing {
            return;
        }
        self.listing = true;
        self.dirty = true;
        #[cfg(not(target_family = "wasm"))]
        let text = cx.text_system().clone();
        cx.spawn(async move |weak,cx|{
            #[cfg(not(target_family="wasm"))]
            let result=Some(cx.background_executor().spawn(async move{
                text.all_font_names().into_iter().filter(|f|!f.starts_with(['.','@'])&&!f.trim().is_empty())
                    .map(|f|{
                        let id=text.resolve_font(&font(f.clone()));
                        let width=|ch|text.advance(id,px(32.),ch).ok().map(|size|size.width);
                        let mono=matches!((width('i'),width('W'),width('0')),(Some(a),Some(b),Some(c)) if a==b&&b==c);
                        (f,mono)
                    }).collect::<BTreeMap<_,_>>()
            }).await);
            #[cfg(target_family="wasm")]
            let result=device_fonts().await.ok().and_then(|v| v.as_string()).and_then(|text|serde_json::from_str(&text).ok());
            let _=weak.update(cx, |studio,cx|{
                let book=&mut studio.look.fonts;
                book.listing=false;
                book.dirty=true;
                if let Some(installed)=result {
                    book.installed=installed;
                    book.listed=true;
                    studio.refresh_appearance(cx);
                }else{
                    studio.flash("Device fonts unavailable",cx);
                    studio.refresh_appearance(cx);
                }
            });
        }).detach();
    }
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=studioHost,catch)]
    async fn load_face(file: &str, device: bool) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace=studioHost)]
    fn font_bytes(value: &JsValue) -> Vec<u8>;
    #[wasm_bindgen(js_namespace=studioHost,catch)]
    async fn device_fonts() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace=studioHost,catch)]
    async fn measured_fonts() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace=studioHost)]
    pub(super) fn can_list_fonts() -> bool;
}
#[cfg(target_family = "wasm")]
async fn bytes(source: &str) -> Result<Vec<Cow<'static, [u8]>>, JsValue> {
    let mut result = Vec::new();
    if let Some(f) = family(source) {
        let mut frames = Vec::with_capacity(f.names.len());
        for file in f.names {
            let bytes = load_face(file, false).await?;
            result.push(Cow::Owned(font_bytes(&bytes)));
            frames.push(bytes);
        }
        if let Some(stem) = f.names[0].strip_suffix(".ttf") {
            let file = format!("{stem}-latin-600-normal.ttf");
            result.push(Cow::Owned(font_bytes(&load_face(&file, false).await?)));
        }
        frame::remember(f, frames);
    } else {
        result.push(Cow::Owned(font_bytes(&load_face(source, true).await?)));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::{Book, MONO, Role, SANS, Settings};
    #[test]
    fn installed_and_bundled_names_are_folded_and_code_requires_fixed_width() {
        let mut book = Book::default();
        for (key, mono) in [
            ("Inter", false),
            ("JetBrains Mono", true),
            ("Noto", false),
            ("Cascadia", true),
            ("cascadia", true),
        ] {
            book.installed.insert(key.into(), mono);
        }
        let code = book.choices(Role::Code);
        assert!(code.contains(&("Cascadia", "Cascadia")));
        assert!(!code.contains(&("Noto", "Noto")));
        assert_eq!(
            code.iter()
                .filter(|(_, name)| *name == "JetBrains Mono")
                .count(),
            1
        );
        let chat = book.choices(Role::Chat);
        assert_eq!(chat[0], ("", "Same as interface"));
        assert_eq!(chat.iter().filter(|(_, name)| *name == "Inter").count(), 1);
        assert_eq!(
            chat.iter()
                .filter(|(_, name)| name.eq_ignore_ascii_case("Cascadia"))
                .count(),
            1
        );
        assert_eq!(chat.last(), Some(&("Noto", "Noto")));
    }
    #[test]
    fn chat_follows_the_resolved_interface_until_explicitly_changed() {
        let mut book = Book::default();
        let mut s = Settings::default();
        s.fonts[0] = "Atkinson Hyperlegible Next Variable".into();
        s.fonts[2] = "Fira Code Variable".into();
        assert_eq!(
            book.resolve_all(&s).map(|f| f.to_string()),
            [SANS, SANS, MONO]
        );
        book.loaded.extend(s.fonts.clone());
        assert_eq!(
            book.resolve_all(&s).map(|f| f.to_string()),
            [
                "Atkinson Hyperlegible Next",
                "Atkinson Hyperlegible Next",
                "Fira Code Light"
            ]
        );
        s.fonts[1] = "Inter Variable".into();
        book.loaded.insert(s.fonts[1].clone());
        assert_eq!(book.resolve_all(&s)[1].as_ref(), "Inter");
    }
}
