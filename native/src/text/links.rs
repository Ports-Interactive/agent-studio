//! Links: which open a page, and the icon each site serves for itself (`src/lib/link-marks.ts`), read
//! on this computer and shown before the link as a browser's tab shows one. A site whose icon is
//! unknown, unreachable or still being read keeps the globe.
use crate::model::{HasModel, Model};
use base64::Engine;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Global, Image, ImageFormat, RenderImage, SharedString,
    Task,
};
use image::{Rgba, RgbaImage, imageops};
use serde_json::json;
use std::{
    borrow::Cow,
    collections::{HashMap, VecDeque},
    sync::Arc,
};

/// Icons read at a time, so that a reply full of links opens no burst of connections.
const READING: usize = 4;

/// A link's page, as a browser writes its address, and the site it is of.
#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    pub address: SharedString,
    pub origin: SharedString,
}

/// The page `href` leads to. Mail, files, paths and anything else no browser opens as a page has
/// none, and its link stays plain.
pub fn site(href: &str) -> Option<Site> {
    let url = url::Url::parse(href).ok()?;
    let is_page = matches!(url.scheme(), "http" | "https") && url.has_host();
    is_page.then(|| Site {
        address: url.as_str().to_owned().into(),
        origin: url.origin().ascii_serialization().into(),
    })
}

/// The memory `href` names, as `memory:its-name`: a link that leads somewhere only in a text that is told
/// where (`Markdown::leads`).
pub fn memory(href: &str) -> Option<SharedString> {
    let name = href.strip_prefix("memory:")?;
    (!name.is_empty()).then(|| name.to_owned().into())
}

#[cfg(any(test, feature = "pictures", feature = "checks"))]
type Opens = dyn Fn(&str) -> Result<(), String>;

/// What opens pages in a test, in the browser's place.
#[cfg(any(test, feature = "pictures", feature = "checks"))]
pub struct Opener(pub std::rc::Rc<Opens>);

#[cfg(any(test, feature = "pictures", feature = "checks"))]
impl Global for Opener {}

/// Opens a page in the browser, as 1.x's `openLink` does: nothing but a page of the web.
pub fn open(address: &str, cx: &App) -> Task<Result<(), String>> {
    if site(address).is_none() {
        return Task::ready(Ok(()));
    }
    #[cfg(any(test, feature = "pictures", feature = "checks"))]
    if let Some(opener) = cx.try_global::<Opener>() {
        return Task::ready((opener.0)(address));
    }
    let address = address.to_owned();
    // Another program answers, which may take its time.
    cx.background_spawn(
        async move { open::that_detached(address).map_err(|error| error.to_string()) },
    )
}

enum Icon {
    /// Asked for, or there is none.
    None,
    Read(Arc<Picture>),
}

/// An icon's pixels, which color others only as far as they are not clear themselves.
struct Picture {
    pixels: RgbaImage,
}

/// How dark all but a few of an icon's pixels are for it to vanish in a dark window, and how light in a
/// light one, of 255.
const INK: [f32; 2] = [64., 222.];
const NEARLY_ALL: f32 = 0.92;

/// The icons read so far, for the app's life.
pub struct Icons {
    sites: HashMap<SharedString, Icon>,
    drawn: HashMap<(SharedString, u32, bool), Arc<RenderImage>>,
    waiting: VecDeque<SharedString>,
    reading: usize,
}

struct Shared(Entity<Icons>);

impl Global for Shared {}

impl Icons {
    fn shared(cx: &mut App) -> Entity<Self> {
        if let Some(shared) = cx.try_global::<Shared>() {
            return shared.0.clone();
        }
        let icons = cx.new(|_| Self {
            sites: HashMap::new(),
            drawn: HashMap::new(),
            waiting: VecDeque::new(),
            reading: 0,
        });
        cx.set_global(Shared(icons.clone()));
        icons
    }

    /// The icon of the site `origin`, `side` of the display's pixels large in a window that is `dark` or
    /// light, once it was read. The first to ask has it read.
    pub fn of(
        origin: &SharedString,
        side: u32,
        dark: bool,
        cx: &mut App,
    ) -> Option<Arc<RenderImage>> {
        let shared = Self::shared(cx);
        let icons = shared.read(cx);
        let picture = match icons.sites.get(origin) {
            Some(Icon::None) => return None,
            Some(Icon::Read(picture)) => picture.clone(),
            None => {
                let origin = origin.clone();
                cx.defer(move |cx| shared.update(cx, |icons, cx| icons.ask(origin, cx)));
                return None;
            }
        };
        let key = (origin.clone(), side, dark);
        if let Some(drawn) = icons.drawn.get(&key) {
            return Some(drawn.clone());
        }
        let drawn = picture.drawn(side, dark);
        let kept = drawn.clone();
        cx.defer(move |cx| {
            shared.update(cx, |icons, _| {
                icons.drawn.insert(key, kept);
            })
        });
        Some(drawn)
    }

    fn ask(&mut self, origin: SharedString, cx: &mut Context<Self>) {
        if self.sites.contains_key(&origin) {
            return;
        }
        self.sites.insert(origin.clone(), Icon::None);
        self.waiting.push_back(origin);
        self.read_next(cx);
    }

    fn read_next(&mut self, cx: &mut Context<Self>) {
        if self.reading >= READING || !cx.has_global::<Model>() {
            return;
        }
        let Some(origin) = self.waiting.pop_front() else {
            return;
        };
        self.reading += 1;
        let asked = cx
            .model()
            .client
            .call("site_icon", json!({ "origin": &*origin }));
        let vectors = cx.svg_renderer();
        cx.spawn(async move |this, cx| {
            let address: Result<Option<String>, String> = asked.await;
            let address = address.ok().flatten();
            let read = cx.background_spawn(async move { read(&address?, vectors) });
            let picture = read.await;
            let _ = this.update(cx, |icons, cx| {
                icons.reading -= 1;
                if let Some(picture) = picture {
                    icons.sites.insert(origin, Icon::Read(Arc::new(picture)));
                    cx.notify();
                }
                icons.read_next(cx);
            });
        })
        .detach();
    }
}

/// The picture of a data URL, or none for anything that is no image.
fn read(address: &str, vectors: gpui_kit::SvgRenderer) -> Option<Picture> {
    let (kind, data) = address.strip_prefix("data:")?.split_once(";base64,")?;
    let format = match kind {
        "image/x-icon" | "image/vnd.microsoft.icon" => ImageFormat::Ico,
        kind => ImageFormat::from_mime_type(kind)?,
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    let image = Image::from_bytes(format, bytes)
        .to_image_data(vectors)
        .ok()?;
    let size = image.size(0);
    let (width, height) = (size.width.0 as u32, size.height.0 as u32);
    let mut pixels = RgbaImage::from_raw(width, height, image.as_bytes(0)?.to_vec())?;
    for Rgba([blue, green, red, alpha]) in pixels.pixels_mut() {
        for color in [blue, green, red] {
            *color = (u32::from(*color) * u32::from(*alpha) / 255) as u8;
        }
    }
    (width > 0 && height > 0).then_some(Picture { pixels })
}

impl Picture {
    /// Whether it is drawn in ink alone that nobody sees in a window that is `dark` or light, as
    /// GitHub's black mark is in a dark one.
    fn vanishes(&self, dark: bool) -> bool {
        let (mut all, mut lost) = (0., 0.);
        for Rgba([blue, green, red, alpha]) in self.pixels.pixels() {
            let seen = f32::from(*alpha) / 255.;
            if seen < 0.25 {
                continue;
            }
            let shade = [(*blue, 0.114), (*green, 0.587), (*red, 0.299)];
            let shade: f32 = shade.iter().map(|(own, part)| f32::from(*own) * part).sum();
            let shade = shade / seen;
            all += seen;
            if (dark && shade < INK[0]) || (!dark && shade > INK[1]) {
                lost += seen;
            }
        }
        all > 0. && lost >= all * NEARLY_ALL
    }

    /// The icon within a square of `side` pixels, its shape kept. It is made smaller as Chromium does
    /// it: from the smallest of its halves that is large enough, each pixel of what lies around it. One
    /// that nobody would see is drawn as light as it was dark.
    fn drawn(&self, side: u32, dark: bool) -> Arc<RenderImage> {
        let turned = self.vanishes(dark);
        let (width, height) = self.pixels.dimensions();
        let share = side as f32 / width.max(height) as f32;
        let fits = |length: u32| ((length as f32 * share).round() as u32).clamp(1, side);
        let (wide, high) = (fits(width), fits(height));
        let mut halved = Cow::Borrowed(&self.pixels);
        while halved.width() / 2 >= wide && halved.height() / 2 >= high {
            let (width, height) = (halved.width() / 2, halved.height() / 2);
            halved = Cow::Owned(imageops::thumbnail(&*halved, width, height));
        }
        let (width, height) = halved.dimensions();
        let place = |at: u32, of: u32, from: u32| {
            let middle = (at as f32 + 0.5) * from as f32 / of as f32;
            (middle - 0.5).clamp(0., from as f32 - 1.)
        };
        let small = RgbaImage::from_fn(wide, high, |x, y| {
            let (x, y) = (place(x, wide, width), place(y, high, height));
            let own = imageops::interpolate_bilinear(&*halved, x, y);
            let Rgba([blue, green, red, alpha]) = own.unwrap_or(Rgba([0; 4]));
            let full = |color: u8| {
                let color = u32::from(color) * 255 / u32::from(alpha).max(1);
                color.min(255) as u8
            };
            let shown = |color: u8| {
                if turned {
                    255 - full(color)
                } else {
                    full(color)
                }
            };
            Rgba([shown(blue), shown(green), shown(red), alpha])
        });
        let mut whole = RgbaImage::new(side, side);
        let (left, top) = ((side - wide) / 2, (side - high) / 2);
        imageops::replace(&mut whole, &small, i64::from(left), i64::from(top));
        Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(
            whole
        )]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_smaller_icon_keeps_its_colors_beside_what_is_clear() {
        let half = |x: u32, _| Rgba(if x < 4 { [0, 0, 255, 255] } else { [0; 4] });
        let icon = Picture {
            pixels: RgbaImage::from_fn(8, 8, half),
        };
        let drawn = icon.drawn(3, true);
        let pixels = drawn.as_bytes(0).unwrap();
        assert_eq!(pixels[12..24], [0, 0, 255, 255, 0, 0, 255, 128, 0, 0, 0, 0]);
    }

    #[test]
    fn an_icon_in_black_alone_is_light_in_a_dark_window() {
        let mark = |x: u32, _| Rgba(if x < 4 { [46, 41, 36, 255] } else { [0; 4] });
        let icon = Picture {
            pixels: RgbaImage::from_fn(8, 8, mark),
        };
        let first = |dark| icon.drawn(8, dark).as_bytes(0).unwrap()[..4].to_vec();
        assert_eq!(first(true), [209, 214, 219, 255]);
        assert_eq!(first(false), [46, 41, 36, 255]);
        // One with a face of its own keeps its colors.
        let own = |x: u32, _| Rgba(if x < 4 { [0, 0, 0, 255] } else { [255; 4] });
        let icon = Picture {
            pixels: RgbaImage::from_fn(8, 8, own),
        };
        assert!(!icon.vanishes(true) && !icon.vanishes(false));
    }

    #[test]
    fn pages_of_the_web_have_a_site_and_nothing_else_has() {
        let of = |href: &str| site(href).map(|site| site.origin.to_string());
        let page = site("https://en.wikipedia.org/wiki/Special:Random?a=1#top").unwrap();
        assert_eq!(
            page.address,
            "https://en.wikipedia.org/wiki/Special:Random?a=1#top"
        );
        assert_eq!(page.origin, "https://en.wikipedia.org");
        assert_eq!(
            site("https://github.com").unwrap().address,
            "https://github.com/"
        );
        assert_eq!(
            of("https://en.wikipedia.org/wiki/Cat"),
            of("https://en.wikipedia.org/")
        );
        // Another scheme, host or port is another site.
        assert_eq!(
            of("http://en.wikipedia.org/").unwrap(),
            "http://en.wikipedia.org"
        );
        assert_eq!(
            of("http://localhost:5173/app").unwrap(),
            "http://localhost:5173"
        );
        for href in [
            "mailto:someone@example.com",
            "javascript:alert(1)",
            "data:text/html,<b>x</b>",
            "file:///c:/notes.md",
            "/docs/readme.md",
            "#section",
            "not a url",
            "",
        ] {
            assert_eq!(site(href), None, "{href}");
        }
    }
}
