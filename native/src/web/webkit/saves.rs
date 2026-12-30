//! What a page of a site has its browser save. It goes on where that page is closed meanwhile, and so it is no view's.
use crate::{kit, viewers::Coming};
use block2::DynBlock;
use gpui_kit::AsyncApp;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message as _, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSData, NSError, NSString, NSURL, NSURLResponse};
use objc2_web_kit::{WKDownload, WKDownloadDelegate};
use std::cell::RefCell;

pub struct Own {
    app: AsyncApp,
    going: RefCell<Vec<(Retained<WKDownload>, Coming)>>,
}

define_class!(
    // SAFETY: NSObject asks nothing of what is made of it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentStudioSaves"]
    #[ivars = Own]
    pub struct Saves;

    unsafe impl NSObjectProtocol for Saves {}

    unsafe impl WKDownloadDelegate for Saves {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn goes(
            &self,
            file: &WKDownload,
            _: &NSURLResponse,
            name: &NSString,
            decide: &DynBlock<dyn Fn(*mut NSURL)>,
        ) {
            let own = self.ivars();
            let coming = own.app.update(|cx| Coming::new(&name.to_string(), cx));
            let coming = match coming {
                Ok(coming) => coming,
                // Without a place to go to it ends, and says so (`fails`).
                Err(_) => return decide.call((std::ptr::null_mut(),)),
            };
            let to = NSString::from_str(&coming.at().to_string_lossy());
            // Without being told that it is a file this would look, on the window's thread.
            let to = NSURL::fileURLWithPath_isDirectory(&to, false);
            own.going.borrow_mut().push((file.retain(), coming));
            decide.call((Retained::as_ptr(&to).cast_mut(),));
        }

        #[unsafe(method(downloadDidFinish:))]
        fn comes(&self, file: &WKDownload) {
            self.ends(file, Ok(()));
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn fails(&self, file: &WKDownload, error: &NSError, _: Option<&NSData>) {
            self.ends(file, Err(error.localizedDescription().to_string()));
        }
    }
);

impl Saves {
    pub fn new(app: AsyncApp, main: MainThreadMarker) -> Retained<Self> {
        let own = Self::alloc(main).set_ivars(Own {
            app,
            going: RefCell::default(),
        });
        // SAFETY: NSObject's own.
        unsafe { msg_send![super(own), init] }
    }

    /// Has a download that began ask here where it goes.
    pub fn take(&self, file: &WKDownload) {
        // SAFETY: this lives as long as the app does.
        unsafe { file.setDelegate(Some(ProtocolObject::from_ref(self))) };
    }

    fn ends(&self, file: &WKDownload, how: Result<(), String>) {
        let own = self.ivars();
        let coming = {
            let mut going = own.going.borrow_mut();
            let at = going
                .iter()
                .position(|(own, _)| std::ptr::eq(&raw const **own, file));
            at.map(|at| going.remove(at).1)
        };
        own.app.update(|cx| match (coming, how) {
            (Some(coming), how) => coming.ends(how, cx),
            (None, Err(error)) => kit::tell(format!("It was not saved: {error}"), cx),
            (None, Ok(())) => {}
        });
    }
}
