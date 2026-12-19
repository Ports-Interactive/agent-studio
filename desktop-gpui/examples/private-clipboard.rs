//! Exercise the same OS clipboard backend the composer and Copy actions use.
//! A hidden *desktop* still shares a window station's clipboard. This standalone
//! process must first create a private station and verify its identity. It never
//! backs up, opens or changes the interactive clipboard.
//! https://learn.microsoft.com/windows/win32/winstation/window-stations

#[cfg(not(windows))]
fn main() {
    panic!("This check needs a private Windows window station");
}

#[cfg(windows)]
fn main() {
    let station = windows_check::private_station();
    gpui_kit::application().run(move |cx| {
        windows_check::roundtrip(cx, &station);
        println!("Private Windows clipboard, Unicode lines and image passed");
        cx.quit();
    });
}

#[cfg(windows)]
mod windows_check {
    use gpui_kit::{App, ClipboardEntry, ClipboardItem, Image, ImageFormat};
    use std::ptr::null;
    use windows_sys::Win32::{
        Foundation::GENERIC_ALL,
        System::{DataExchange::GetClipboardSequenceNumber, StationsAndDesktops::*},
        UI::WindowsAndMessaging::{CWF_CREATE_ONLY, WSF_VISIBLE},
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    // Process lifetime owns the station and its single desktop. Do not
    // restore or switch an existing UI process. Nothing here is inheritable.
    pub(super) struct Station(Vec<u16>);

    impl Station {
        fn verify(&self) {
            let mut name = vec![0u16; self.0.len()];
            let mut flags = USEROBJECTFLAGS::default();
            let mut actual = 0;
            // SAFETY: Win32 receives writable buffers with their exact byte
            // sizes. All handles used here belong to this process.
            unsafe {
                let current = GetProcessWindowStation();
                assert!(!current.is_null());
                assert_ne!(
                    GetUserObjectInformationW(
                        current,
                        UOI_NAME,
                        name.as_mut_ptr().cast(),
                        size_of_val(name.as_slice()) as u32,
                        &mut actual
                    ),
                    0
                );
                assert!(name == self.0, "Lost the private window station");
                assert_ne!(
                    GetUserObjectInformationW(
                        current,
                        UOI_FLAGS,
                        (&raw mut flags).cast(),
                        size_of_val(&flags) as u32,
                        &mut actual
                    ),
                    0
                );
            }
            assert_eq!(flags.dwFlags & WSF_VISIBLE as u32, 0);
        }
    }

    pub(super) fn private_station() -> Station {
        let station;
        // Try the logon-specific default, then a dedicated name on machines
        // that allow it. Both paths require a new station. A hidden desktop
        // in a pre-existing station cannot isolate the clipboard.
        // SAFETY: owned UTF-16 names are NUL terminated and no pointers are
        // retained. Reject a name collision instead of opening an existing object.
        unsafe {
            let original = GetProcessWindowStation();
            let mut private = CreateWindowStationW(null(), CWF_CREATE_ONLY, GENERIC_ALL, null());
            if private.is_null() {
                let first = std::io::Error::last_os_error();
                let nonce = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos();
                let custom = wide(&format!("AgentStudioTest-{}-{nonce}", std::process::id()));
                private =
                    CreateWindowStationW(custom.as_ptr(), CWF_CREATE_ONLY, GENERIC_ALL, null());
                assert!(
                    !private.is_null(),
                    "Could not create a private station (default {first}, named {}). No clipboard access.",
                    std::io::Error::last_os_error()
                );
            }
            assert_ne!(original, private);
            let mut bytes = 0;
            GetUserObjectInformationW(private, UOI_NAME, std::ptr::null_mut(), 0, &mut bytes);
            assert!(bytes > 2 && bytes.is_multiple_of(2));
            let mut name = vec![0u16; bytes as usize / 2];
            assert_ne!(
                GetUserObjectInformationW(
                    private,
                    UOI_NAME,
                    name.as_mut_ptr().cast(),
                    bytes,
                    &mut bytes
                ),
                0
            );
            assert!(
                !String::from_utf16_lossy(&name[..name.len() - 1]).eq_ignore_ascii_case("WinSta0")
            );
            station = Station(name);
            assert_ne!(SetProcessWindowStation(private), 0);
            station.verify();
            let desktop = CreateDesktopW(
                wide("Test").as_ptr(),
                null(),
                null(),
                0,
                GENERIC_ALL,
                null(),
            );
            assert!(!desktop.is_null(), "{}", std::io::Error::last_os_error());
            assert_ne!(SetThreadDesktop(desktop), 0);
        }
        station.verify();
        station
    }

    pub(super) fn roundtrip(cx: &mut App, station: &Station) {
        let exchange = |item: ClipboardItem| {
            station.verify();
            // SAFETY: no arguments or stored state. Both sequence reads are
            // on the private station selected before initializing GPUI.
            let before = unsafe { GetClipboardSequenceNumber() };
            cx.write_to_clipboard(item);
            station.verify();
            assert_ne!(
                unsafe { GetClipboardSequenceNumber() },
                before,
                "No Windows write"
            );
            cx.read_from_clipboard().expect("No Windows read")
        };
        let code = "São Paulo\t東京 🚆\nfn café() {}\n".repeat(8192);
        let result = exchange(ClipboardItem::new_string(code.replace('\n', "\r\n")));
        assert!(
            result.text().as_deref() == Some(&code),
            "Selected code changed"
        );
        let bytes = include_bytes!("../../static/icons/icon-192.png");
        let png = Image::from_bytes(ImageFormat::Png, bytes.to_vec());
        let pasted = exchange(ClipboardItem::new_image(&png));
        assert!(pasted.text().is_none());
        assert!(
            matches!(pasted.entries.as_slice(), [ClipboardEntry::Image(image)] if
            image.format == ImageFormat::Png && image.bytes.starts_with(bytes)
            && image.bytes[bytes.len()..].iter().all(|&byte| byte == 0))
        );
        let final_text = exchange(ClipboardItem::new_string("ready".into()));
        assert_eq!(final_text.entries.len(), 1);
        assert_eq!(final_text.text().as_deref(), Some("ready"));
    }
}
