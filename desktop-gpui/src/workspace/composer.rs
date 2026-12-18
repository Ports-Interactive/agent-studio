use super::*;

impl Studio {
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn pick_images(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        let session = self.session;
        let owner = self.ws().key();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach images".into()),
        });
        cx.spawn(async move |weak, app| {
            let paths = match picker.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(Ok(None)) => return,
                _ => {
                    let _ = weak.update(app, |s, cx| s.warn("Could not choose images.", cx));
                    return;
                }
            };
            for path in paths {
                let _ = weak.update(app, |s, cx| {
                    if session == s.session && s.ws().key() == owner {
                        s.attach_path(owner.clone(), path, cx)
                    }
                });
            }
        })
        .detach();
    }
}
