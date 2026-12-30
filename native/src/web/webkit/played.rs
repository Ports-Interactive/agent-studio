//! A claude.ai of this computer's own, for the checks alone (scripts/native-web-smoke.mjs): where that is, and whose
//! certificate the pages take, for which nobody else vouches.
use objc2::{
    class, ffi, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Sel},
    sel,
};
use objc2_foundation::{NSArray, NSURLAuthenticationChallenge, NSURLCredential};
use objc2_web_kit::WKWebsiteDataStore;
use std::{
    ffi::{CString, c_char, c_void},
    mem::transmute,
};

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_endpoint_create_host(host: *const c_char, port: *const c_char) -> *mut AnyObject;
    fn nw_proxy_config_create_http_connect(
        proxy: *mut AnyObject,
        tls: *mut AnyObject,
    ) -> *mut AnyObject;
}

/// The port here at which something leads every address to the played one, where there is one.
fn port() -> Option<CString> {
    let port = std::env::var("NATIVE_SITE_PORT").ok()?;
    CString::new(port).ok()
}

/// Has the pages that keep what they do in `store` go there.
pub fn leads(store: &WKWebsiteDataStore) {
    let Some(port) = port() else { return };
    // SAFETY: the functions as macOS 14 has them, which give what they make to keep.
    unsafe {
        let proxy = nw_endpoint_create_host(c"127.0.0.1".as_ptr(), port.as_ptr());
        let proxy = Retained::from_raw(proxy).expect("a place here");
        let leads = nw_proxy_config_create_http_connect(
            Retained::as_ptr(&proxy).cast_mut(),
            std::ptr::null_mut(),
        );
        let leads = Retained::from_raw(leads).expect("a way there");
        let () = msg_send![store, setProxyConfigurations: &*NSArray::from_retained_slice(&[leads])];
    }
}

/// What the pages answer a server that shows its certificate: that they trust it, where it is the played one.
pub fn trusts(asks: &NSURLAuthenticationChallenge) -> Option<Retained<NSURLCredential>> {
    port()?;
    // SAFETY: as the system declares them: the first two give what is asked about and what that has of the server's, or
    // none, and the third makes of that what trusts it. The last two are not among the bindings, and what WebKit asks
    // with only hands the first on, which objc2 takes for a call it does not know.
    unsafe {
        type Reads = unsafe extern "C" fn(*const AnyObject, Sel) -> *const c_void;
        type Makes = unsafe extern "C" fn(*const AnyClass, Sel, *const c_void) -> *mut AnyObject;
        let send = ffi::objc_msgSend as *const c_void;
        let (reads, makes) = (
            transmute::<*const c_void, Reads>(send),
            transmute::<*const c_void, Makes>(send),
        );
        let own = std::ptr::from_ref(asks).cast();
        let space = reads(own, sel!(protectionSpace)).cast();
        let shows = reads(space, sel!(serverTrust));
        if shows.is_null() {
            return None;
        }
        Retained::retain(makes(class!(NSURLCredential), sel!(credentialForTrust:), shows).cast())
    }
}
