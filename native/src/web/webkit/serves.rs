//! What the app's own pages load, answered by the app (files.rs). WebKit has an app answer for schemes of its own
//! alone, so each of the app's addresses is a scheme here: `studio-file://localhost/…` is
//! `http://studio-file.localhost/…` (native/web/src/system.ts).
use crate::{client::Client, web::files};
use agent_studio_core::runtime;
use futures::{SinkExt, StreamExt, channel::mpsc};
use gpui_kit::AsyncApp;
use http::{
    Response, StatusCode,
    header::{CONTENT_LENGTH, CONTENT_RANGE, HeaderMap},
};
use objc2::{
    AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message as _, define_class,
    msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{
    NSData, NSError, NSHTTPURLResponse, NSMutableDictionary, NSString, NSURL, NSURLErrorDomain,
    NSURLErrorNetworkConnectionLost, ns_string,
};
use objc2_web_kit::{WKURLSchemeHandler, WKURLSchemeTask, WKWebView};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

/// The app's own addresses, each a scheme.
pub const SCHEMES: [&str; 4] = [
    "studio-app",
    "studio-artifact",
    "studio-file",
    "studio-image",
];
/// Where the page that holds the others is.
pub const HOST: &str = "studio-app://localhost/";

type Task = ProtocolObject<dyn WKURLSchemeTask>;

/// A piece of an answer, as WebKit is handed them.
enum Piece {
    Head(StatusCode, HeaderMap),
    Body(Vec<u8>),
    End,
    /// It could not be read to its end.
    Fail,
}

pub struct Serving {
    client: Option<Client>,
    app: AsyncApp,
    /// What pages asked for and wait for, by a number of its own: where one lay that was stopped another may lie next,
    /// while the rest of the answer to the first is on its way. WebKit ends the app over an answer to one that was
    /// stopped, and over one without a head.
    asked: RefCell<HashMap<u64, Retained<Task>>>,
    /// How many were asked for.
    count: Cell<u64>,
}

define_class!(
    // SAFETY: NSObject asks nothing of what is made of it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AgentStudioServes"]
    #[ivars = Serving]
    pub struct Serves;

    unsafe impl NSObjectProtocol for Serves {}

    unsafe impl WKURLSchemeHandler for Serves {
        #[unsafe(method(webView:startURLSchemeTask:))]
        fn start(&self, _: &WKWebView, task: &Task) {
            self.answer(task);
        }

        #[unsafe(method(webView:stopURLSchemeTask:))]
        fn stop(&self, _: &WKWebView, task: &Task) {
            let mut asked = self.ivars().asked.borrow_mut();
            asked.retain(|_, own| !std::ptr::addr_eq(&raw const **own, task));
        }
    }
);

impl Serves {
    pub fn new(client: Option<Client>, app: AsyncApp, main: MainThreadMarker) -> Retained<Self> {
        let own = Self::alloc(main).set_ivars(Serving {
            client,
            app,
            asked: RefCell::default(),
            count: Cell::new(0),
        });
        // SAFETY: NSObject's own.
        unsafe { msg_send![super(own), init] }
    }

    /// The page that asked is gone, of which WebKit says nothing.
    pub fn forget(&self) {
        self.ivars().asked.borrow_mut().clear();
    }

    fn answer(&self, task: &Task) {
        // SAFETY: reads what a task that began asks for.
        let request = unsafe { task.request() };
        let Some(url) = request.URL() else {
            // SAFETY: a task that began, and that nothing answers.
            return unsafe { task.didFailWithError(&failure()) };
        };
        let address = url.absoluteString().map(|url| url.to_string());
        let address = as_kept(&address.unwrap_or_default());
        let range = request.valueForHTTPHeaderField(ns_string!("Range"));
        let range = range.map(|range| range.to_string());
        let id = self.ivars().count.get() + 1;
        self.ivars().count.set(id);
        self.ivars().asked.borrow_mut().insert(id, task.retain());
        // Of a large file no more is read than WebKit was handed: one piece waits, and one is on its way.
        let (hands, mut handed) = mpsc::channel(0);
        let client = self.ivars().client.clone();
        let read = move |range| {
            let (client, address) = (client.clone(), address.clone());
            async move { files::read(client, &address, range).await }
        };
        runtime::spawn(serve(read, range, hands));
        let own = self.retain();
        self.ivars()
            .app
            .spawn(async move |_| {
                while let Some(piece) = handed.next().await {
                    if !own.hand_on(id, &url, piece) {
                        break;
                    }
                }
            })
            .detach();
    }

    /// Hands WebKit a piece of the answer `id` waits for, unless it does no more.
    fn hand_on(&self, id: u64, url: &NSURL, piece: Piece) -> bool {
        // It may ask for something else, or stop another, while it takes this.
        let asked = &self.ivars().asked;
        let task = match piece {
            Piece::End | Piece::Fail => asked.borrow_mut().remove(&id),
            _ => asked.borrow().get(&id).cloned(),
        };
        let Some(task) = task else { return false };
        let head = match &piece {
            Piece::Head(status, headers) => head(url, *status, headers),
            _ => None,
        };
        // SAFETY: a task that was neither stopped nor finished takes a response, its data and its end, or why that
        // never comes.
        unsafe {
            match piece {
                Piece::Head(..) => match head {
                    Some(head) => task.didReceiveResponse(&head),
                    None => return self.hand_on(id, url, Piece::Fail),
                },
                Piece::Body(bytes) => task.didReceiveData(&NSData::from_vec(bytes)),
                Piece::End => task.didFinish(),
                Piece::Fail => {
                    task.didFailWithError(&failure());
                    return false;
                }
            }
        }
        true
    }
}

/// What an answer ends with that did not come, or not to its end.
fn failure() -> Retained<NSError> {
    // SAFETY: the system's own name.
    NSError::new(NSURLErrorNetworkConnectionLost, unsafe { NSURLErrorDomain })
}

/// An address of WebKit's as the app writes it.
fn as_kept(address: &str) -> String {
    match address.split_once("://localhost") {
        Some((scheme, rest)) => format!("http://{scheme}.localhost{rest}"),
        None => address.to_owned(),
    }
}

fn head(
    url: &NSURL,
    status: StatusCode,
    headers: &HeaderMap,
) -> Option<Retained<NSHTTPURLResponse>> {
    let fields = NSMutableDictionary::<NSString, NSString>::new();
    for (name, value) in headers {
        if let Ok(value) = value.to_str() {
            let name = NSString::from_str(name.as_str());
            fields.insert(&*name, &*NSString::from_str(value));
        }
    }
    NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
        NSHTTPURLResponse::alloc(),
        url,
        status.as_u16() as isize,
        Some(ns_string!("HTTP/1.1")),
        Some(&fields),
    )
}

/// Hands on what `read` gives of a file, a `range` of it or all, for as long as somebody takes it.
async fn serve<F: Future<Output = Response<Vec<u8>>>>(
    read: impl Fn(Option<String>) -> F,
    range: Option<String>,
    mut hands: mpsc::Sender<Piece>,
) {
    let named_a_range = range.is_some();
    let first = read(range).await;
    let part = Part::of(&first);
    if first.status() == StatusCode::PARTIAL_CONTENT
        && !part.is_some_and(|part| named_a_range || part.start == 0)
    {
        // It became shorter as it was read.
        let _ = hands.send(Piece::Fail).await;
        return;
    }
    let part = part.filter(|_| !named_a_range);
    let (mut head, body) = first.into_parts();
    // Who names no range takes what comes for the whole file, of which the core answers a part.
    if let Some(part) = part {
        head.status = StatusCode::OK;
        head.headers.remove(CONTENT_RANGE);
        head.headers.insert(CONTENT_LENGTH, part.size.into());
    } else {
        head.headers.insert(CONTENT_LENGTH, body.len().into());
    }
    let mut left = part.filter(|part| part.end < part.size);
    let taken = async {
        hands.send(Piece::Head(head.status, head.headers)).await?;
        hands.send(Piece::Body(body)).await?;
        while let Some(last) = left {
            let next = read(Some(format!("bytes={}-", last.end))).await;
            let Some(part) = Part::of(&next).filter(|part| part.follows(last)) else {
                // The file changed or went meanwhile.
                return hands.send(Piece::Fail).await;
            };
            hands.send(Piece::Body(next.into_body())).await?;
            left = Some(part).filter(|part| part.end < part.size);
        }
        hands.send(Piece::End).await
    };
    // Nobody takes any more of it.
    let _ = taken.await;
}

/// Which bytes of a file an answer holds, and how large all of it is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    start: u64,
    end: u64,
    size: u64,
}

impl Part {
    fn of(answer: &Response<Vec<u8>>) -> Option<Self> {
        if answer.status() != StatusCode::PARTIAL_CONTENT {
            return None;
        }
        let range = answer.headers().get(CONTENT_RANGE)?.to_str().ok()?;
        let (range, size) = range.strip_prefix("bytes ")?.split_once('/')?;
        let (first, last) = range.split_once('-')?;
        let part = Self {
            start: first.parse().ok()?,
            end: last.parse::<u64>().ok()? + 1,
            size: size.parse().ok()?,
        };
        let is_whole = part.start + answer.body().len() as u64 == part.end;
        (is_whole && part.end <= part.size).then_some(part)
    }

    /// Whether it goes on where `last` ended, in a file as large as that was of.
    fn follows(self, last: Self) -> bool {
        self.start == last.end && self.end > last.end && self.size == last.size
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::files::Lent;
    use futures::executor::block_on;

    #[test]
    fn an_address_is_that_of_the_app() {
        let kept = as_kept("studio-file://localhost/run/0/call%207?x=://localhost");
        assert_eq!(
            kept,
            "http://studio-file.localhost/run/0/call%207?x=://localhost"
        );
        assert_eq!(as_kept(HOST), files::HOST);
        assert_eq!(
            SCHEMES.map(|scheme| format!("http://{scheme}.localhost/")),
            files::ADDRESSES
        );
        assert_eq!(as_kept("https://example.com/"), "https://example.com/");
    }

    /// What comes of it: the status, or 0 where not even that came, the length it says, whether it says a range, all
    /// bytes, and whether it ends well.
    type Came = (u16, String, bool, Vec<u8>, bool);

    fn served<F: Future<Output = Response<Vec<u8>>>>(
        read: impl Fn(Option<String>) -> F,
        range: Option<&str>,
    ) -> Came {
        let (hands, mut handed) = mpsc::channel(0);
        let serves = serve(read, range.map(str::to_owned), hands);
        let (mut told, mut body, mut ended) = (None, Vec::<u8>::new(), None);
        let takes = async {
            while let Some(piece) = handed.next().await {
                assert_eq!(ended, None, "something came after its end");
                match piece {
                    Piece::Head(status, headers) => told = Some((status, headers)),
                    Piece::Body(bytes) => body.extend(bytes),
                    Piece::End => ended = Some(true),
                    Piece::Fail => ended = Some(false),
                }
            }
        };
        block_on(futures::future::join(serves, takes));
        let ended = ended.expect("it ends");
        let Some((status, headers)) = told else {
            return (0, String::new(), false, body, ended);
        };
        let length = headers[CONTENT_LENGTH].to_str().unwrap().to_owned();
        let ranged = headers.contains_key(CONTENT_RANGE);
        (status.as_u16(), length, ranged, body, ended)
    }

    #[test]
    fn a_file_comes_as_it_was_asked_for() {
        let asked = |address: String, range: Option<&str>| {
            served(
                |range| {
                    let address = address.clone();
                    async move { files::read(None, &address, range).await }
                },
                range,
            )
        };
        let bytes: Vec<u8> = (0..100).collect();
        let lent = Lent::new(bytes.clone(), "audio/wav");
        let whole = asked(lent.address(), None);
        assert_eq!(whole, (200, "100".into(), false, bytes.clone(), true));
        let part = asked(lent.address(), Some("bytes=10-19"));
        assert_eq!(part, (206, "10".into(), true, bytes[10..20].to_vec(), true));
        let gone = asked("http://studio-app.localhost/nothing".into(), None);
        assert_eq!((gone.0, gone.4), (404, true));
    }

    fn answer(status: u16, range: &str, body: &[u8]) -> Response<Vec<u8>> {
        let answer = Response::builder().status(status);
        let answer = answer.header("Content-Range", range);
        answer.body(body.to_vec()).unwrap()
    }

    #[test]
    fn a_file_that_comes_in_parts_is_whole_or_fails() {
        let whole = |second: (u16, &str, &[u8])| {
            let (status, range, body) = second;
            let read = |asked: Option<String>| {
                let next = match asked.as_deref() {
                    None => answer(206, "bytes 0-1/5", &[1, 2]),
                    Some("bytes=2-") => answer(status, range, body),
                    Some(other) => panic!("{other} was read"),
                };
                async move { next }
            };
            let (status, length, ranged, body, ended) = served(read, None);
            assert_eq!((status, length.as_str(), ranged), (200, "5", false));
            (body, ended)
        };
        assert_eq!(
            whole((206, "bytes 2-4/5", &[3, 4, 5])),
            (vec![1, 2, 3, 4, 5], true)
        );
        for (what, second) in [
            ("it went", (404, "", &[][..])),
            ("it is shorter", (206, "bytes 2-2/3", &[3])),
            ("it is longer", (206, "bytes 2-5/6", &[3, 4, 5, 6])),
            ("another part came", (206, "bytes 0-4/5", &[1, 2, 3, 4, 5])),
            ("less came than is said", (206, "bytes 2-4/5", &[3])),
        ] {
            assert_eq!(whole(second), (vec![1, 2], false), "{what}");
        }
    }

    #[test]
    fn a_file_that_became_shorter_as_it_was_read_fails() {
        let failed = (0, String::new(), false, Vec::new(), false);
        for (range, asked) in [("bytes 0-4/5", None), ("bytes 2-4/5", Some("bytes=2-4"))] {
            let read = |_| async move { answer(206, range, &[1, 2]) };
            assert_eq!(served(read, asked), failed, "{range}");
        }
        // Nor is what lies further on the beginning of it.
        let read = |_| async { answer(206, "bytes 3-4/5", &[4, 5]) };
        assert_eq!(served(read, None), failed);
        assert_eq!(served(read, Some("bytes=3-4")).0, 206);
    }

    #[test]
    fn a_part_says_where_it_lies() {
        let bytes = [0; 10];
        let part = |status, range| Part::of(&answer(status, range, &bytes));
        let (start, end, size) = (0, 10, 100);
        assert_eq!(part(206, "bytes 0-9/100"), Some(Part { start, end, size }));
        for (status, range) in [
            (200, "bytes 0-9/100"),
            (416, "bytes */100"),
            (206, "bytes 0-9/*"),
            (206, "bytes 0-9/8"),
            (206, "bytes 0-8/100"),
        ] {
            assert_eq!(part(status, range), None, "{range}");
        }
    }
}
