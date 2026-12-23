use super::at;
use agent_studio_native::ui::{icon, measured};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Window, div};

const SIZES: [f32; 9] = [11., 12., 13., 14., 15., 16., 17., 18., 20.];

pub fn draw(_: &mut Window, _: &mut App) -> AnyElement {
    let mut icons = div();
    for (row, size) in SIZES.into_iter().enumerate() {
        for place in 0..6u8 {
            let name = if place % 2 == 1 { "laptop" } else { "settings" };
            let own = f32::from(place);
            let shown = measured(format!("{size} at {place}"), icon(name, size));
            icons = icons.child(
                at(
                    24. + own * 40. + own / 6.,
                    12. + row as f32 * 28. + own / 6.,
                )
                .child(shown),
            );
        }
    }
    icons.into_any_element()
}
