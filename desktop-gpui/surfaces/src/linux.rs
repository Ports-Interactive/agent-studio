//! A single GTK owner for the X11 children of the GPUI window. Dispatch and
//! page callbacks both run on its GLib context. The GPUI thread only enqueues
//! commands, including disconnect and final shutdown.
mod page;

use crate::{
    Event, Surfaces,
    core::{Command, Controller, Feedback},
};
use async_channel::{Receiver, Sender};
use gtk::{gdk, glib, prelude::*};
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

const UNAVAILABLE: &str = "Could not start the embedded browser.";

struct Window {
    id: u32,
    scale: f64,
    root: PathBuf,
    submit: Feedback,
    incoming: Receiver<Command>,
    events: Sender<Event>,
    retired: Sender<()>,
}

fn isolated(root: &Path) -> Result<bool, String> {
    const INVALID: &str = "Choose an initialized Agent Studio 2.0 profile.";
    let plain = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_file());
    let marker = root.join(".studio-gpui");
    let test = root.join(".studio-qa");
    let normal = root.join(".studio-native");
    if !root.is_absolute()
        || !root.symlink_metadata().is_ok_and(|m| m.is_dir())
        || !plain(&marker)
        || std::fs::read_to_string(marker).ok().as_deref() != Some("agent-studio/2")
        || root
            .join(".studio-installed-clis")
            .try_exists()
            .map_err(|_| INVALID)?
    {
        return Err(INVALID.into());
    }
    match (test.try_exists(), normal.try_exists()) {
        (Ok(true), Ok(false)) if plain(&test) => Ok(true),
        (Ok(false), Ok(true)) if plain(&normal) => Ok(false),
        _ => Err(INVALID.into()),
    }
}

async fn control(window: Window) {
    let factory = page::Browser {
        parent: window.id,
        scale: window.scale,
        submit: window.submit,
        isolated: isolated(&window.root),
    };
    let mut controller = Controller::new(factory, window.events);
    while let Ok(cmd) = window.incoming.recv().await {
        if !controller.handle(cmd) {
            break;
        }
    }
    drop(controller);
    // The parent lives on another X11 connection. Ensure every child has
    // finished using its XID before GPUI is allowed to destroy that parent.
    if gtk::is_initialized_main_thread()
        && let Some(display) = gdk::Display::default()
    {
        display.sync();
    }
    let _ = window.retired.try_send(());
}

fn x11() -> bool {
    // A new text-only window pays nothing for GTK or a WebKit process.
    thread_local! {
        static SUPPORTED: bool = gtk::init().is_ok()
            && gdk::Display::default().is_some_and(|d| d.is::<gdkx11::X11Display>());
    }
    SUPPORTED.with(|value| *value)
}

fn owner(rx: Receiver<Window>) {
    let runner = glib::MainLoop::new(None, false);
    let stop = runner.clone();
    glib::MainContext::default().spawn_local(async move {
        while let Ok(window) = rx.recv().await {
            glib::MainContext::default().spawn_local(control(window));
        }
        stop.quit();
    });
    runner.run();
}

pub(super) fn start(id: u32, scale: f32, profile: &Path) -> Result<Surfaces, String> {
    static OWNER: OnceLock<Result<Sender<Window>, String>> = OnceLock::new();
    if id == 0 || !scale.is_finite() || scale <= 0. {
        return Err("Invalid X11 window.".into());
    }
    let owner = OWNER
        .get_or_init(|| {
            let (tx, rx) = async_channel::unbounded();
            std::thread::Builder::new()
                .name("studio-webkit".into())
                .spawn(move || owner(rx))
                .map_err(|_| UNAVAILABLE)?;
            Ok(tx)
        })
        .as_ref()
        .map_err(Clone::clone)?;
    let (tx, incoming) = async_channel::unbounded();
    let (out, events) = async_channel::unbounded();
    let submit = Feedback::channel(tx);
    let (retired, closed) = async_channel::bounded(1);
    owner
        .try_send(Window {
            id,
            scale: scale.into(),
            root: profile.to_owned(),
            submit: submit.clone(),
            incoming,
            events: out,
            retired,
        })
        .map_err(|_| UNAVAILABLE)?;
    Ok(Surfaces {
        submit,
        events,
        closed,
    })
}
