//! Local-only capability, bound to one open dialog and its workspace.
//! Never pass device roots, IDs or commands through a remote host.
use super::*;

const RETRY: &str = "Read chats from this computer again.";

impl Studio {
    pub(super) fn read_device(&mut self, epoch: u64, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.ws();
        let view = ws.revisions.view.clone();
        let Some(host) = ws.native.as_ref().filter(|host| !host.server) else {
            return view.update(cx, |v, cx| v.sources(epoch, Err(RETRY.into()), cx));
        };
        let client = host.client.clone();
        self.revision_work(
            w,
            cx,
            move || client.device_history(),
            move |s, result, _, cx| {
                if !view.read(cx).accepts(epoch) || !view.read(cx).device() {
                    return;
                }
                let sources = result.and_then(|(scope, raw)| {
                    let listed = Source::parse(raw)?;
                    s.ws_mut().revisions.device = Some(Arc::new(scope));
                    Ok(listed)
                });
                view.update(cx, |v, cx| v.sources(epoch, sources, cx));
            },
        );
    }

    pub(super) fn list_device(
        &mut self,
        epoch: u64,
        source: Source,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let view = ws.revisions.view.clone();
        let Some(scope) = ws.revisions.device.clone() else {
            return view.update(cx, |v, cx| v.listed(epoch, &source, Err(RETRY.into()), cx));
        };
        let copy = source.clone();
        self.revision_work(
            w,
            cx,
            move || {
                let raw = scope.list(&copy.id)?;
                Listing::parse(copy, raw)
            },
            move |_, result, _, cx| {
                if view.read(cx).accepts(epoch) {
                    view.update(cx, |v, cx| v.listed(epoch, &source, result, cx));
                }
            },
        );
    }

    pub(super) fn import_device(
        &mut self,
        epoch: u64,
        job: Job,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ws = self.ws();
        let Some(scope) = ws.revisions.device.clone() else {
            return ws
                .revisions
                .view
                .clone()
                .update(cx, |v, cx| v.imported(epoch, &job, Err(RETRY.into()), cx));
        };
        let args = job.args();
        self.revision_work(
            w,
            cx,
            move || scope.import(args),
            move |s, result, w, cx| s.convert_import(epoch, job, result, w, cx),
        );
    }
}
