//! A place in a sound as its player shows it, and where a key moves it (src/lib/media-time.ts).

/// A place in a sound or its length: 0:42, 3:15, 1:02:03.
pub fn text(seconds: f64) -> String {
    let whole = if seconds.is_finite() {
        seconds.max(0.) as u64
    } else {
        0
    };
    let (hours, minutes, rest) = (whole / 3600, whole / 60 % 60, whole % 60);
    match hours {
        0 => format!("{minutes}:{rest:02}"),
        _ => format!("{hours}:{minutes:02}:{rest:02}"),
    }
}

/// Where a key moves a player's position, or none for one it leaves alone: the arrows five seconds
/// back or on, Page Up and Page Down a tenth of the sound, Home and End to either end.
pub fn after(key: &str, time: f64, length: f64) -> Option<f64> {
    let to = match key {
        "left" | "down" => time - 5.,
        "right" | "up" => time + 5.,
        "pagedown" => time - length / 10.,
        "pageup" => time + length / 10.,
        "home" => 0.,
        "end" => length,
        _ => return None,
    };
    Some(to.max(0.).min(length))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_shows_as_minutes_and_seconds_with_hours_once_it_has_them() {
        let read = |seconds| text(seconds);
        assert_eq!(read(0.), "0:00");
        assert_eq!(read(42.9), "0:42");
        assert_eq!(read(195.), "3:15");
        assert_eq!(read(3723.), "1:02:03");
        assert_eq!(read(36_000.), "10:00:00");
        // What a player can report before it knows.
        for unknown in [f64::NAN, f64::INFINITY, -3.] {
            assert_eq!(read(unknown), "0:00");
        }
    }

    #[test]
    fn the_keys_of_a_slider_move_the_position_within_the_sound() {
        assert_eq!(after("right", 10., 60.), Some(15.));
        assert_eq!(after("up", 58., 60.), Some(60.));
        assert_eq!(after("left", 3., 60.), Some(0.));
        assert_eq!(after("pageup", 10., 200.), Some(30.));
        assert_eq!(after("pagedown", 10., 200.), Some(0.));
        assert_eq!(after("home", 42., 60.), Some(0.));
        assert_eq!(after("end", 42., 60.), Some(60.));
        assert_eq!(after("enter", 42., 60.), None);
    }
}
