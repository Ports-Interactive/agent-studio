//! Colors in the display's own primaries. The shaders convert what they draw (`as_displayed` in
//! shaders.hlsl); this converts the few colors that reach the window without them.

use gpui::Rgba;

/// From linear sRGB to a display's primaries, a row for each, or nothing to convert.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct DisplayColors(pub(crate) Option<[[f32; 3]; 3]>);

impl DisplayColors {
    /// What the shaders read: each row, and whether there is anything to convert.
    pub(crate) fn uniforms(&self) -> [[f32; 4]; 3] {
        self.0.map_or([[0.0; 4]; 3], |rows| {
            rows.map(|[red, green, blue]| [red, green, blue, 1.0])
        })
    }

    /// An sRGB color as the frame holds it.
    pub(crate) fn show(&self, color: Rgba) -> Rgba {
        let Some(rows) = self.0 else {
            return color;
        };
        let light = [color.r, color.g, color.b].map(|value| {
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        });
        let [r, g, b] = rows.map(|row| {
            let light = (row[0] * light[0] + row[1] * light[1] + row[2] * light[2]).clamp(0.0, 1.0);
            if light <= 0.0031308 {
                light * 12.92
            } else {
                1.055 * light.powf(1.0 / 2.4) - 0.055
            }
        });
        Rgba {
            r,
            g,
            b,
            a: color.a,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A quantum dot OLED display, by its measured primaries.
    pub(crate) const WIDE: DisplayColors = DisplayColors(Some([
        [0.748_82, 0.234_56, 0.016_75],
        [0.051_15, 0.949_56, -0.000_8],
        [0.011_87, 0.070_55, 0.917_84],
    ]));

    /// What Chromium makes of colors on that display, as a WebView2 on it draws them.
    pub(crate) const SHOWN: [([u8; 3], [u8; 3]); 9] = [
        ([0, 0, 255], [35, 0, 246]),
        ([255, 0, 0], [224, 64, 28]),
        ([0, 255, 0], [133, 249, 75]),
        ([36, 145, 218], [85, 142, 213]),
        ([218, 109, 36], [197, 118, 53]),
        ([182, 182, 36], [181, 182, 66]),
        ([109, 36, 72], [97, 43, 71]),
        ([36, 36, 36], [36, 36, 36]),
        ([255, 255, 255], [255, 255, 255]),
    ];

    #[test]
    fn colors_come_out_as_browsers_show_them() {
        for (color, shown) in SHOWN {
            let [r, g, b] = color.map(|value| f32::from(value) / 255.0);
            let got = WIDE.show(Rgba { r, g, b, a: 0.5 });
            assert_eq!(got.a, 0.5);
            for (got, shown) in [got.r, got.g, got.b].into_iter().zip(shown) {
                let off = got * 255.0 - f32::from(shown);
                assert!(off.abs() < 1.0, "{color:?}: {got} for {shown}");
            }
        }
        let gray = Rgba {
            r: 0.2,
            g: 0.2,
            b: 0.2,
            a: 1.0,
        };
        assert_eq!(DisplayColors(None).show(gray), gray);
    }
}
