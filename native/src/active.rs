//! Has Slack, Discord and the like show their user as active while nobody is at the computer, off
//! unless chosen (Settings, This computer). They ask Windows how long ago its keyboard or pointer was
//! used last, and call somebody away by that: Discord after ten minutes, Slack after thirty. So the app
//! gives Windows a sign of use whenever nobody did for a while, whether or not its window shows, and
//! keeps the computer awake. The app's own watch over a window that stands still goes by the same
//! number, and is told only what somebody did (`user_idle`). See docs/promises/desktop.md.
use crate::model::HasModel;
use gpui_kit::App;

#[cfg(not(windows))]
use other as system;
#[cfg(windows)]
use windows as system;

pub use system::user_idle;

/// What Settings and Find call it.
pub const NAME: &str = "Show me as active in Slack and Discord";
/// Whether it can be chosen here, as on Windows alone so far. macOS has an app that gives such signs ask
/// its user first.
pub const OFFERED: bool = cfg!(windows);
/// Where this device keeps that it is chosen.
const KEPT: &str = "agent-studio.active";

pub fn is_chosen(cx: &App) -> bool {
    OFFERED && cx.model().device.read(cx).get(KEPT) == Some("on")
}

pub fn choose(on: bool, cx: &mut App) {
    let device = cx.model().device.clone();
    let kept = on.then(|| "on".to_owned());
    device.update(cx, |device, cx| device.set(KEPT, kept, cx));
}

/// Goes by what is chosen, for the app's life.
pub fn begin(cx: &mut App) {
    follow(system::Signs::begin, cx);
}

/// Has what `start` gives last for as long as it is chosen.
fn follow<T: 'static>(start: impl Fn() -> T + 'static, cx: &mut App) {
    let device = cx.model().device.clone();
    let mut signs = is_chosen(cx).then(&start);
    cx.observe(&device, move |_, cx| {
        let chosen = is_chosen(cx);
        if chosen != signs.is_some() {
            signs = chosen.then(&start);
        }
    })
    .detach();
}

#[cfg(windows)]
mod windows {
    use agent_studio_core::shutdown::{Awake, stay_awake};
    use std::{
        sync::{Mutex, MutexGuard, PoisonError, mpsc},
        time::Duration,
    };
    use windows_sys::Win32::{
        System::SystemInformation::GetTickCount64,
        UI::Input::KeyboardAndMouse::{
            GetLastInputInfo, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
            LASTINPUTINFO, SendInput,
        },
    };

    /// How long nobody uses the computer before the app gives a sign. It is less than a minute, the
    /// least that Windows' settings have for turning the screen off, for a screen saver and for locking:
    /// any of those would come before a later sign, and the last shows its user as away.
    const UNUSED: Duration = Duration::from_secs(50);
    /// A code Windows gives to no key. F15, which others take for this, writes a "~" into some
    /// consoles, and is a macro of keyboards that have it.
    const NO_KEY: u16 = 0xE8;
    /// Within how many milliseconds Windows counts a sign: at once, but that a program which listens to
    /// all keys may hold it for a second.
    const COUNTED: u64 = 1_000;

    /// The last sign, in Windows' milliseconds: when it was given, and when somebody had used the computer
    /// last before.
    static LAST: Mutex<Option<Sign>> = Mutex::new(None);

    #[derive(Clone, Copy)]
    struct Sign {
        at: u64,
        before: u64,
    }

    /// Gives the signs and keeps the computer awake until it is dropped.
    pub struct Signs {
        _ends: mpsc::Sender<()>,
        _awake: Option<Awake>,
    }

    impl Signs {
        pub fn begin() -> Self {
            let (ends, ended) = mpsc::channel();
            let _ = std::thread::Builder::new()
                .name("signs-of-use".into())
                .spawn(move || {
                    // Any other answer is that the sender went.
                    while ended.recv_timeout(sign()) == Err(mpsc::RecvTimeoutError::Timeout) {}
                });
            Self {
                _ends: ends,
                _awake: stay_awake("Its user shows as active"),
            }
        }
    }

    fn last_sign() -> MutexGuard<'static, Option<Sign>> {
        LAST.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Now, in milliseconds since Windows started.
    fn now() -> u64 {
        // SAFETY: reads the tick count.
        unsafe { GetTickCount64() }
    }

    fn since(at: u64) -> Duration {
        Duration::from_millis(now().saturating_sub(at))
    }

    /// When the computer was used last, which a sign counts as.
    fn used() -> Option<u64> {
        let mut info = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // SAFETY: the structure is sized for the call, which fills it in.
        if unsafe { GetLastInputInfo(&mut info) } == 0 {
            return None;
        }
        // It tells the lower half of the time alone, which begins anew after 49 days.
        let now = now();
        let ago = (now as u32).wrapping_sub(info.dwTime);
        Some(now.saturating_sub(ago.into()))
    }

    /// When somebody used it last, where `used` is its last use of all. One that is no later than the last
    /// sign is counted is a sign itself, or was known as that one was given.
    fn by_hand(used: u64, last: Option<Sign>) -> u64 {
        last.filter(|sign| used <= sign.at + COUNTED)
            .map_or(used, |sign| sign.before)
    }

    /// How long since anyone used this computer's keyboard or pointer.
    pub fn user_idle() -> Option<Duration> {
        let used = used()?;
        Some(since(by_hand(used, *last_sign())))
    }

    /// Gives a sign if nobody used the computer for long enough, and answers how long the next can wait.
    fn sign() -> Duration {
        let Some(used) = used() else {
            return UNUSED;
        };
        let unused = since(used);
        if unused < UNUSED {
            return UNUSED - unused;
        }
        // Known before it is given, so that nobody takes it for somebody's.
        let before = by_hand(used, *last_sign());
        *last_sign() = Some(Sign { at: now(), before });
        // Windows takes none behind the lock screen, where Slack and Discord go by that anyway, and none
        // while a program that runs as administrator is in front, nor does it take a moved pointer then.
        release_no_key();
        UNUSED
    }

    /// Lets go of a key that nobody pressed: Windows counts it as use, and no program answers it.
    fn release_no_key() {
        let released = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: NO_KEY,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        // SAFETY: hands over one input, its size given.
        unsafe { SendInput(1, &released, size_of::<INPUT>() as i32) };
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn what_the_app_did_is_nobodys_use() {
            let sign = |at| {
                let before = 10_000;
                Some(Sign { at, before })
            };
            // Windows counts one at once, or a moment later where some program listens to all keys.
            for used in [60_000, 60_016, 61_000] {
                assert_eq!(by_hand(used, sign(60_000)), 10_000);
            }
            // It takes none at times: what it counted last was somebody's, or an older sign.
            for used in [10_000, 60_000] {
                assert_eq!(by_hand(used, sign(110_000)), 10_000);
            }
            // Somebody is back, or there was no sign yet.
            assert_eq!(by_hand(61_001, sign(60_000)), 61_001);
            assert_eq!(by_hand(60_000, None), 60_000);
        }

        /// It needs a minute in which nobody is at the computer: `cargo test --lib active -- --ignored`.
        #[test]
        #[ignore = "gives the computer of whoever runs it a sign of use, after 50 seconds without one"]
        fn windows_takes_a_sign_for_use_and_the_app_does_not() {
            loop {
                let waits = sign();
                if last_sign().is_some() {
                    break;
                }
                std::thread::sleep(waits);
            }
            std::thread::sleep(Duration::from_millis(COUNTED));
            assert!(
                since(used().unwrap()) < UNUSED,
                "Windows took none: is it locked, or a program in front that runs as administrator?"
            );
            assert!(user_idle().unwrap() >= UNUSED);
        }
    }
}

#[cfg(not(windows))]
mod other {
    use std::time::Duration;

    pub struct Signs;

    impl Signs {
        pub fn begin() -> Self {
            Self
        }
    }

    pub fn user_idle() -> Option<Duration> {
        None
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::model::{Model, staged::Staged};
    use gpui_kit::TestAppContext;
    use serde_json::json;
    use std::{cell::Cell, rc::Rc};

    /// Stands in for the signs, and counts itself while it is there.
    struct Counted(Rc<Cell<u32>>);

    impl Drop for Counted {
        fn drop(&mut self) {
            self.0.set(self.0.get() - 1);
        }
    }

    fn followed(chosen: bool, cx: &mut TestAppContext) -> (Rc<Cell<u32>>, Staged) {
        let there = Rc::new(Cell::new(0));
        let counts = there.clone();
        let staged = cx.update(|cx| {
            let staged = Model::stage(json!({}), 0, cx);
            if chosen {
                choose(true, cx);
            }
            let start = move || {
                counts.set(counts.get() + 1);
                Counted(counts.clone())
            };
            follow(start, cx);
            staged
        });
        cx.run_until_parked();
        (there, staged)
    }

    #[gpui_kit::test]
    fn signs_are_given_only_while_that_is_chosen(cx: &mut TestAppContext) {
        let (there, _staged) = followed(false, cx);
        assert_eq!(there.get(), 0, "it is off unless chosen");
        for (on, count) in [(true, 1), (true, 1), (false, 0), (true, 1)] {
            cx.update(|cx| choose(on, cx));
            // Something else the device keeps changes.
            let device = cx.update(|cx| cx.model().device.clone());
            let other = on.then(|| "1".to_owned());
            device.update(cx, |device, cx| device.set("width", other, cx));
            cx.run_until_parked();
            assert_eq!(there.get(), count, "chosen: {on}");
        }
    }

    #[gpui_kit::test]
    fn a_start_goes_on_as_it_was_chosen(cx: &mut TestAppContext) {
        let (there, _staged) = followed(true, cx);
        assert_eq!(there.get(), 1);
    }
}
