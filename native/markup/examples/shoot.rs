//! Lays out and draws what a browser's page holds (native/pictures/mock/dump.mjs), each element with
//! its tag, classes and text by the window's own sheets, and writes where every one of them came to
//! lie beside a picture of it, for native/pictures/mock/compare.mjs to set beside the browser's own:
//! `shoot <sheet folder> <fonts folder> <out folder> <dump.json>…`.
use agent_studio_markup::{El, Face, Faces, Own, Page, Sheet, el_of, notes, svg};
use anyhow::{Context as _, Result};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Context, Font, FontFallbacks, FontFeatures, FontStyle,
    FontWeight, HeadlessAppContext, IntoElement, Render, SharedString, TextRenderingMode, Window,
    point, px, size,
};
use serde_json::{Value, json};
use std::{
    borrow::Cow, cell::RefCell, collections::HashMap, path::Path, path::PathBuf, rc::Rc, sync::Arc,
    time::Duration,
};

/// Those of the page, in its order.
const SHEETS: [&str; 8] = [
    "app", "parts", "history", "made", "flows", "ways", "desk", "pixels",
];

struct Shown {
    root: Rc<Value>,
}

impl Render for Shown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut count = 0;
        built(&self.root, &mut count)
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// The numbers in the parentheses after `name`.
fn told_after(style: &str, name: &str) -> Vec<f32> {
    let inside = style
        .split_once(name)
        .and_then(|(_, after)| after.split_once(')'));
    let parts = inside
        .map(|(inside, _)| inside.split(','))
        .into_iter()
        .flatten();
    parts
        .filter_map(|part| part.trim().trim_end_matches("px").parse().ok())
        .collect()
}

/// The element a dump tells of, numbered in the order they stand in.
fn built(told: &Value, count: &mut u32) -> El {
    let number = *count;
    *count += 1;
    let mut el = match told.get("svg") {
        Some(source) => svg(text(source)),
        None => {
            let mut sign = text(&told["t"]).to_owned();
            for class in told["c"].as_array().into_iter().flatten() {
                sign.push('.');
                sign.push_str(text(class));
            }
            el_of(&sign)
        }
    };
    el = el.note(number);
    for (name, value) in told["a"].as_object().into_iter().flatten() {
        el = el.attr(name, text(value));
    }
    if told.get("svg").is_none()
        && let Some(style) = told["s"].as_str()
    {
        el = el.style(style);
        // What a page scales as it was drawn is laid out larger or smaller here, and moved by what
        // it says of its own size.
        if let Some(zoom) = told_after(style, "scale(").first() {
            let by = told_after(style, "translate(");
            let at = |index: usize| by.get(index).copied().unwrap_or(0.) / zoom;
            let (x, y) = (at(0), at(1));
            el = el.style(format!(
                "scale: 1; zoom: {zoom}; transform: none; translate: {x}px {y}px"
            ));
        }
        let at = style
            .split(';')
            .find_map(|part| part.trim().strip_prefix("--at:"));
        let at = at.and_then(|at| at.trim().strip_suffix('%')?.parse::<f32>().ok());
        if let Some(at) = at.filter(|_| told["t"] == "input") {
            el = el.thumb(at / 100.);
        }
    }
    el = el
        .checked(told["checked"] == true)
        .disabled(told["disabled"] == true);
    if let Some([x, y]) = told["scrolled"].as_array().map(Vec::as_slice) {
        let of = |value: &Value| px(value.as_f64().unwrap_or(0.) as f32);
        el = el.scrolled(point(of(x), of(y)));
    }
    match (told["value"].as_str(), told["placeholder"].as_str()) {
        (Some(value), _) if !value.is_empty() => el = el.child(value.to_owned()),
        (_, Some(hint)) => el = el.hint(hint.to_owned()),
        _ => {}
    }
    if let Some(rows) = told["a"]["rows"]
        .as_str()
        .or((told["t"] == "textarea").then_some("2"))
    {
        el = el.rows(rows.parse().unwrap_or(2));
    }
    for inside in told["k"].as_array().into_iter().flatten() {
        el = match inside["x"].as_str() {
            Some(text) => el.child(text.to_owned()),
            None => el.child(built(inside, count)),
        };
    }
    el
}

/// The families the page names, in the files beside the window.
fn faces() -> Faces {
    let known: RefCell<HashMap<String, Rc<Face>>> = RefCell::default();
    Rc::new(move |family: &str, cx: &App| {
        if let Some(face) = known.borrow().get(family) {
            return face.clone();
        }
        let first = family.split(',').next().unwrap_or_default().trim();
        let first = first.trim_matches(['"', '\'']);
        let own = match first {
            "sans-serif" | "system-ui" | "Segoe UI" => "Segoe UI",
            "monospace" | "Consolas" => "Consolas",
            "serif" => "Times New Roman",
            own => own,
        };
        let mut features = vec![("kern".to_owned(), 1)];
        if own.contains("Mono") {
            features.push(("zero".to_owned(), 0));
        }
        let features = FontFeatures(Arc::new(features));
        let features = match own {
            "Source Serif 4" => features.with_optical_size(14.),
            _ => features,
        };
        let mut face = Face {
            family: SharedString::from(own.to_owned()),
            fallbacks: FontFallbacks::from_fonts(vec!["Geist".into(), "Segoe UI".into()]),
            features: features.clone(),
            ascent: 1.,
            descent: 0.,
        };
        let text = cx.text_system();
        let font = text.resolve_font(&Font {
            family: face.family.clone(),
            features,
            fallbacks: None,
            weight: FontWeight(400.),
            style: FontStyle::Normal,
        });
        let em = px(1000.);
        face.ascent = text.ascent(font, em) / em;
        face.descent = text.descent(font, em).abs() / em;
        let face = Rc::new(face);
        known.borrow_mut().insert(family.to_owned(), face.clone());
        face
    })
}

fn headless_renderer() -> Result<Option<Box<dyn gpui_kit::PlatformHeadlessRenderer>>> {
    #[cfg(windows)]
    return Ok(Some(Box::new(
        gpui_platform_windows::D3D11HeadlessRenderer::new()?,
    )));
    #[cfg(not(windows))]
    gpui_kit::platform::current_headless_renderer()
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let sheets = PathBuf::from(args.next().context("which sheets?")?);
    let fonts = PathBuf::from(args.next().context("which fonts?")?);
    let out = PathBuf::from(args.next().context("into which folder?")?);
    std::fs::create_dir_all(&out)?;
    let sources: Vec<String> = SHEETS
        .iter()
        .map(|name| std::fs::read_to_string(sheets.join(format!("{name}.css"))))
        .collect::<Result<_, _>>()?;
    let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
    let sheet = Rc::new(Page::read(&sources));
    for unread in &sheet.unread {
        println!("not read: {unread}");
    }
    let mut files = Vec::new();
    for file in std::fs::read_dir(&fonts)? {
        let path = file?.path();
        let kind = path.extension().and_then(|kind| kind.to_str());
        if matches!(kind, Some("ttf" | "otf")) {
            files.push(Cow::Owned(std::fs::read(path)?));
        }
    }
    let platform = gpui_kit::platform::current_platform(false);
    let system = platform.text_system();
    let mut cx = HeadlessAppContext::with_platform(system, Arc::new(()), headless_renderer);
    cx.update(|cx| {
        // Edge smooths letters in shades of gray on a display of this scale.
        cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
        gpui_kit::use_browser_layout();
        cx.text_system().add_fonts(files)
    })?;
    for dump in args {
        let name = Path::new(&dump).file_stem().context("a dump's name")?;
        let name = name.to_string_lossy().into_owned();
        let began = std::time::Instant::now();
        if let Err(error) = shoot(&mut cx, &sheet, Path::new(&dump), &out, &name) {
            println!("{name}: {error:#}");
            continue;
        }
        println!("{name} {} ms", began.elapsed().as_millis());
    }
    Ok(())
}

fn shoot(
    cx: &mut HeadlessAppContext,
    sheet: &Rc<Sheet>,
    dump: &Path,
    out: &Path,
    name: &str,
) -> Result<()> {
    let told: Value = serde_json::from_slice(&std::fs::read(dump)?)?;
    let [width, height] = [0, 1].map(|at| told["size"][at].as_f64().unwrap_or(100.) as f32);
    let root = Rc::new(told["root"].clone());
    let shown = root.clone();
    let sheet = sheet.clone();
    cx.update(|cx| Page::show(sheet, Rc::new(Own::default()), faces(), cx));
    let window = cx.open_window(size(px(width), px(height)), |_, cx| {
        cx.new(|_| Shown { root: shown })
    })?;
    let window = AnyWindowHandle::from(window);
    cx.simulate_window_scale_factor_change(window, 1.5);
    let mut spent = Duration::ZERO;
    for _ in 0..4 {
        cx.run_until_parked();
        notes::taken();
        let began = std::time::Instant::now();
        cx.update_window(window, |_, window, cx| {
            window.simulate_next_frame(cx);
            window.refresh();
            window.draw(cx).clear(cx);
        })?;
        spent = began.elapsed();
        cx.advance_clock(Duration::from_millis(50));
    }
    let mut places: HashMap<u32, [f32; 4]> = HashMap::new();
    for (number, bounds) in notes::taken() {
        let own = [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()]
            .map(|side| side.as_f32());
        // An element over more than one line is as large as all of them, as a browser tells it.
        let all = places.entry(number).or_insert(own);
        *all = [
            all[0].min(own[0]),
            all[1].min(own[1]),
            all[2].max(own[2]),
            all[3].max(own[3]),
        ];
    }
    let places: serde_json::Map<String, Value> = places
        .into_iter()
        .map(|(number, [left, top, right, bottom])| {
            (
                number.to_string(),
                json!([left, top, right - left, bottom - top]),
            )
        })
        .collect();
    std::fs::write(
        out.join(format!("{name}.native.json")),
        serde_json::to_vec(&json!({ "places": places, "frame": spent.as_secs_f64() * 1000. }))?,
    )?;
    let image = cx.capture_screenshot(window)?;
    image.save(out.join(format!("{name}.native.png")))?;
    Ok(())
}
