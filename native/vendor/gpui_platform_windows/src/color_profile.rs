//! What a display makes of colors, as its ICC profile has it. Windows converts nothing for a
//! profile by itself, so a window that hands it sRGB colors shows them as strong as the display
//! goes. Browsers convert what they draw, and so does GPUI's renderer, as [`display_colors`] says.

use ::windows::{
    Win32::{
        Devices::Display::{
            DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
            DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
            DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_MODE_INFO,
            DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo,
            GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
        },
        Graphics::Gdi::{CreateDCW, DeleteDC, HMONITOR},
        UI::ColorSystem::GetICMProfileW,
    },
    core::{PCWSTR, PWSTR},
};
use gpui_util::ResultExt;

use crate::display::get_monitor_info;

/// Three primaries, a column each, in CIE XYZ under D50, as ICC profiles have them.
type Primaries = [[f32; 3]; 3];

const SRGB: Primaries = [
    [0.436_065_67, 0.385_147_1, 0.143_066_4],
    [0.222_488_4, 0.716_873_17, 0.060_607_91],
    [0.013_916_016, 0.097_076_416, 0.714_096_07],
];
const D50: [f32; 3] = [0.9642, 1.0, 0.8249];

/// From linear sRGB to the primaries of the display `monitor`, a row for each of them. None where
/// sRGB colors go to the display as they are: it has no profile, or that of an sRGB display, or
/// Windows converts colors itself, as it does in HDR and with automatic color management.
///
/// As in Chromium, a profile gives its primaries alone, and the display is taken to turn numbers
/// into light as sRGB does.
pub(crate) fn display_colors(monitor: HMONITOR) -> Option<[[f32; 3]; 3]> {
    if std::env::var("GPUI_DISABLE_COLOR_PROFILES").is_ok_and(|disabled| disabled == "1") {
        return None;
    }
    let device = get_monitor_info(monitor).log_err()?.szDevice;
    if is_managed_by_windows(&device) {
        return None;
    }
    let profile = std::fs::read(profile_path(&device)?).log_err()?;
    from_srgb(&primaries(&profile)?)
}

fn from_srgb(display: &Primaries) -> Option<[[f32; 3]; 3]> {
    let inverse = inverse(display)?;
    let to_display: [[f32; 3]; 3] = std::array::from_fn(|row| {
        std::array::from_fn(|column| (0..3).map(|at| inverse[row][at] * SRGB[at][column]).sum())
    });
    let is_srgb = to_display.iter().enumerate().all(|(row, values)| {
        values.iter().enumerate().all(|(column, value)| {
            let same = if row == column { 1.0 } else { 0.0 };
            (value - same).abs() < 0.002
        })
    });
    (!is_srgb).then_some(to_display)
}

/// The primaries of an ICC profile, unless it describes the display in tables alone or for another
/// white, which Chromium does not take either.
fn primaries(profile: &[u8]) -> Option<Primaries> {
    let number = |at: usize| Some(u32::from_be_bytes(*profile.get(at..)?.first_chunk()?));
    let column = |name: &[u8; 4]| {
        let tags = number(128)? as usize;
        let tag = (0..tags)
            .map(|tag| 132 + tag * 12)
            .find(|at| profile.get(*at..at + 4) == Some(name.as_slice()))?;
        let at = number(tag + 4)? as usize;
        if profile.get(at..at + 4)? != b"XYZ " {
            return None;
        }
        // Signed, with sixteen bits after the point.
        let fixed = |at| Some(number(at)? as i32 as f32 / 65536.0);
        Some([fixed(at + 8)?, fixed(at + 12)?, fixed(at + 16)?])
    };
    let [red, green, blue] = [column(b"rXYZ")?, column(b"gXYZ")?, column(b"bXYZ")?];
    let rows: Primaries = std::array::from_fn(|row| [red[row], green[row], blue[row]]);
    let is_under_d50 = rows
        .iter()
        .zip(D50)
        .all(|(row, white)| (row.iter().sum::<f32>() - white).abs() <= 0.04);
    is_under_d50.then_some(rows)
}

fn inverse(m: &Primaries) -> Option<Primaries> {
    // The part of the determinant that leaves a row and a column out, with its sign.
    let part = |row: usize, column: usize| {
        let (r1, r2) = ((row + 1) % 3, (row + 2) % 3);
        let (c1, c2) = ((column + 1) % 3, (column + 2) % 3);
        m[r1][c1] * m[r2][c2] - m[r1][c2] * m[r2][c1]
    };
    let determinant: f32 = (0..3).map(|column| m[0][column] * part(0, column)).sum();
    (determinant.abs() > 1e-6).then(|| {
        std::array::from_fn(|row| std::array::from_fn(|column| part(column, row) / determinant))
    })
}

/// The file of the profile Windows has for a display.
fn profile_path(device: &[u16; 32]) -> Option<String> {
    unsafe {
        let context = CreateDCW(PCWSTR(device.as_ptr()), None, None, None);
        if context.is_invalid() {
            return None;
        }
        // Asked for its length first.
        let mut length = 0;
        let _ = GetICMProfileW(context, &mut length, None);
        let mut path = vec![0u16; length as usize];
        let found = GetICMProfileW(context, &mut length, Some(PWSTR(path.as_mut_ptr())));
        let _ = DeleteDC(context);
        let end = path.iter().position(|unit| *unit == 0)?;
        found
            .as_bool()
            .then(|| String::from_utf16_lossy(&path[..end]))
    }
}

/// Whether Windows converts the colors of a display itself, whose profile then has no say.
fn is_managed_by_windows(device: &[u16; 32]) -> bool {
    let (mut path_count, mut mode_count) = (0, 0);
    let paths = unsafe {
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
            .is_err()
        {
            return false;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        let read = QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        );
        if read.is_err() {
            return false;
        }
        paths.truncate(path_count as usize);
        paths
    };
    paths.iter().any(|path| {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..Default::default()
        };
        let mut color = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                size: size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            },
            ..Default::default()
        };
        // Bit 1 is HDR, or wide color with automatic color management, which bit 2 enforces.
        unsafe {
            DisplayConfigGetDeviceInfo(&mut source.header) == 0
                && source.viewGdiDeviceName == *device
                && DisplayConfigGetDeviceInfo(&mut color.header) == 0
                && color.Anonymous.value & 0b110 != 0
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ICC profile of nothing but the primaries `columns`, a column each.
    fn profile(columns: [[f32; 3]; 3]) -> Vec<u8> {
        let mut file = vec![0; 128];
        file.extend(3u32.to_be_bytes());
        for (at, name) in [b"rXYZ", b"gXYZ", b"bXYZ"].into_iter().enumerate() {
            file.extend(name);
            file.extend((168 + at as u32 * 20).to_be_bytes());
            file.extend(20u32.to_be_bytes());
        }
        for column in columns {
            file.extend(b"XYZ \0\0\0\0");
            for value in column {
                file.extend(((value * 65536.0).round() as i32).to_be_bytes());
            }
        }
        file
    }

    #[test]
    fn a_wide_display_shows_srgb_less_strong_and_whites_as_they_are() {
        // A quantum dot OLED display, measured.
        let wide = profile([
            [0.56255, 0.24908, 0.00327],
            [0.25581, 0.68881, 0.04362],
            [0.14583, 0.06209, 0.778],
        ]);
        let colors = from_srgb(&primaries(&wide).unwrap()).unwrap();
        for row in colors {
            assert!((row.iter().sum::<f32>() - 1.0).abs() < 0.001, "{colors:?}");
        }
        // Pure red is a little green and blue there, and not all the red it has.
        let red = colors.map(|row| row[0]);
        assert!(red[0] > 0.7 && red[0] < 0.8, "{red:?}");
        assert!(red[1] > 0.03 && red[1] < 0.06, "{red:?}");
        assert!(red[2] > 0.01 && red[2] < 0.02, "{red:?}");
    }

    #[test]
    fn what_says_nothing_of_a_display_leaves_colors_as_they_are() {
        let columns = |primaries: Primaries| -> [[f32; 3]; 3] {
            std::array::from_fn(|column| primaries.map(|row| row[column]))
        };
        let srgb = profile(columns(SRGB));
        assert_eq!(from_srgb(&primaries(&srgb).unwrap()), None);
        // Another white, a file cut short and one of tables alone.
        let warm = SRGB.map(|row| [row[0] * 1.2, row[1], row[2]]);
        assert_eq!(primaries(&profile(columns(warm))), None);
        assert_eq!(primaries(&srgb[..200]), None);
        assert_eq!(primaries(&[0; 132]), None);
        assert_eq!(primaries(&[]), None);
    }
}
