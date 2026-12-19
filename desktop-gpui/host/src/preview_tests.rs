//! Exercise a fresh headless instance for each revision, as show_artifact does.
//! Runs only on request. The source has no URLs or workspace inputs.
use crate::page_preview::render;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{collections::HashSet, time::Duration};
use tokio_util::sync::CancellationToken;

#[tokio::test]
#[ignore = "Requires the isolated Chromium or Edge preview environment"]
async fn revision_previews_finish_with_four_distinct_frames() {
    #[cfg(windows)]
    {
        let root = std::env::temp_dir();
        let home = root.join("home");
        assert_eq!(
            std::env::var_os("USERPROFILE").as_deref(),
            Some(home.as_os_str())
        );
        assert!(crate::profile::plain(&home, true));
        crate::profile::prepare_local_app_data(&home).unwrap();
    }
    for revision in 1..=8 {
        let source = format!(
            r#"<!doctype html><title>Clock {revision}</title>
                <style>
                body {{ background:#fbf7ee;color:#16271c }}
                @media(prefers-color-scheme:dark) {{ body {{ background:#16271c;color:#fbf7ee }} }}
                </style><h1>Clock {revision}</h1><button>Activate</button>"#
        );
        let cancel = CancellationToken::new();
        let work = render(&source, &cancel);
        tokio::pin!(work);
        let preview = tokio::select! {
            result = &mut work => result.expect("four browser views"),
            _ = tokio::time::sleep(Duration::from_secs(150)) => {
                cancel.cancel();
                let _ = work.await;
                panic!("No preview for fixture {revision}");
            }
        };
        let mut images = HashSet::new();
        assert_eq!(preview.views.len(), 4);
        for (view, (width, height, theme)) in preview.views.into_iter().zip([
            (1100, 800, "light"),
            (1100, 800, "dark"),
            (390, 844, "light"),
            (390, 844, "dark"),
        ]) {
            assert_eq!((view.width, view.theme), (width, theme));
            let bytes = STANDARD.decode(view.png).expect("picture");
            assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
            assert_eq!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()), width);
            assert_eq!(
                u32::from_be_bytes(bytes[20..24].try_into().unwrap()),
                height
            );
            assert!(images.insert(bytes), "repeated picture for {width} {theme}");
        }
        eprintln!("Verified revision {revision}");
    }
}
