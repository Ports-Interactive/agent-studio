//! The browser can draw its platform fonts without exposing their files.
//! Use the selected CSS face for ink and advances and the matching loaded
//! Geist face for the native line layout. The alias is internal to GPUI.
#[cfg(target_family = "wasm")]
use super::{Book, Context, Studio, measured_fonts};
use super::{MONO, Role, SANS};

#[path = "../../../vendor/gpui_platform_web/src/css_family.rs"]
mod css_family;
pub(super) use css_family::CssFace;

fn alias(source: &str, role: Role, measured_mono: Option<bool>) -> Option<String> {
    let (kind, basis, name) = match (source, role, measured_mono) {
        ("system" | "serif", Role::Code, _) => ("mono", MONO, ""),
        ("system", _, _) => ("sans", SANS, ""),
        ("serif", _, _) => ("serif", SANS, ""),
        (name, _, Some(true)) => ("mono", MONO, name),
        (name, Role::Interface | Role::Chat, Some(false)) => ("sans", SANS, name),
        _ => return None,
    };
    Some(format!("{}{kind}/{basis}/{name}", css_family::PREFIX))
}

#[cfg(target_family = "wasm")]
impl Book {
    pub(in crate::appearance) fn request_measured(&mut self, cx: &Context<Studio>) {
        if self.measuring || self.measured.is_some() {
            return;
        }
        self.measuring = true;
        cx.spawn(async move |weak, cx| {
            let measured = measured_fonts()
                .await
                .ok()
                .and_then(|v| v.as_string())
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            let _ = weak.update(cx, |studio, cx| {
                let fonts = &mut studio.look.fonts;
                fonts.measuring = false;
                fonts.measured = Some(measured);
                fonts.dirty = true;
                studio.refresh_appearance(cx);
            });
        })
        .detach();
    }

    pub(super) fn browser_alias(&self, source: &str, role: Role) -> Option<String> {
        // A device font explicitly chosen from the permission-gated
        // catalog uses its own bytes, including its OpenType features.
        let mono = self
            .measured
            .as_ref()
            .and_then(|catalog| catalog.get(source))
            .filter(|_| !self.installed.contains_key(source))
            .copied();
        alias(source, role, mono)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_system_stack_uses_its_role_and_keeps_the_device_key_outside_css() {
        for (key, role, basis, name) in [
            ("system", Role::Interface, SANS, "system-ui"),
            ("serif", Role::Chat, SANS, "Georgia"),
            ("system", Role::Code, MONO, "Menlo"),
        ] {
            let selector = alias(key, role, None).unwrap();
            let face = CssFace::parse(&selector).unwrap();
            assert_eq!(face.basis, basis);
            assert!(face.stack().contains(name));
            assert!(!face.stack().contains(css_family::PREFIX));
        }
    }

    #[test]
    fn only_measured_names_supplement_the_font_catalog() {
        let key = "Arial";
        assert!(alias(key, Role::Interface, None).is_none());
        assert!(alias(key, Role::Code, Some(false)).is_none());
        let selected = alias(key, Role::Chat, Some(false)).unwrap();
        let face = CssFace::parse(&selected).unwrap();
        assert!(!face.monospace());
        assert!(face.stack().starts_with("\"Arial\","));
        let mono = alias("Menlo", Role::Code, Some(true)).unwrap();
        assert!(CssFace::parse(&mono).unwrap().monospace());
    }
}
