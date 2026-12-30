//! What the page a view holds says to it (native/web/src/app.ts), whichever system's view that is.
use super::{browser::Told, wheel::Reach};
use serde_json::Value;

/// Something the app's own page said.
#[derive(Debug, PartialEq)]
pub enum Said {
    /// It can be told what to show.
    Ready,
    /// What a turn of the wheel would do now.
    Reach(Reach),
    /// Something for the window.
    Told(Told),
}

/// What `message` says, unless it is of another page than the view serves now, of which `turn` is the number: what
/// it showed before may still speak.
pub fn of(message: &str, turn: u64) -> Option<Said> {
    let said: Value = serde_json::from_str(message).ok()?;
    let kind = said["type"].as_str()?;
    if kind == "ready" {
        return Some(Said::Ready);
    }
    if said["turn"] != turn {
        return None;
    }
    let along = |name: &str| said[name].as_f64().unwrap_or_default() as f32;
    Some(match kind {
        "shown" => Said::Told(Told::Shown),
        "wheel" => Said::Reach(serde_json::from_value(said).ok()?),
        "wheelLeft" => Said::Told(Told::WheelLeft {
            x: along("x"),
            y: along("y"),
        }),
        _ => Said::Told(Told::Said(said)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_page_is_heard_while_the_view_serves_it() {
        let says = |said: Value| of(&said.to_string(), 3);
        assert_eq!(
            says(json!({ "type": "ready", "turn": 0 })),
            Some(Said::Ready)
        );
        let shown = Some(Said::Told(Told::Shown));
        assert_eq!(says(json!({ "type": "shown", "turn": 3 })), shown);
        assert_eq!(says(json!({ "type": "shown", "turn": 2 })), None);
        let height = json!({ "type": "height", "height": 96, "turn": 3 });
        let told = Some(Said::Told(Told::Said(height.clone())));
        assert_eq!(says(height), told);
        let left = json!({ "type": "wheelLeft", "x": 0, "y": -4.5, "turn": 3 });
        let told = Told::WheelLeft { x: 0., y: -4.5 };
        assert_eq!(says(left), Some(Said::Told(told)));
        let sides = json!({ "type": "wheel", "up": false, "down": true, "left": false,
            "right": false, "keeps": false, "turn": 3 });
        let reach = Reach {
            down: true,
            ..Reach::default()
        };
        assert_eq!(says(sides), Some(Said::Reach(reach)));
        assert_eq!(of("no message", 3), None);
        assert_eq!(says(json!(["ready"])), None);
    }
}
