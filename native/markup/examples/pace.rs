//! How long a whole window takes to be drawn anew by the sheets: `pace <sheets> <fonts> <dump> [frames]`.
//! Its elements are built from what a dump tells before the first frame, as the window's own code has
//! them at hand.
use agent_studio_markup::{El, Face, Faces, Own, Page, el_of, svg};
use anyhow::{Context as _, Result};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Context, Font, FontFallbacks, FontFeatures, FontStyle,
    FontWeight, HeadlessAppContext, IntoElement, Render, SharedString, Window, px, size,
};
use serde_json::Value;
use std::{
    borrow::Cow, cell::RefCell, collections::HashMap, path::Path, rc::Rc, sync::Arc, time::Instant,
};

enum Node {
    Text(SharedString),
    /// How it is made, and what is in it.
    El(Box<dyn Fn() -> El>, Vec<Node>),
}

struct Shown(Node);

impl Render for Shown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let Node::El(..) = &self.0 else {
            unreachable!("the root is an element")
        };
        built(&self.0)
    }
}

fn built(node: &Node) -> El {
    let Node::El(make, inside) = node else {
        unreachable!("only elements hold others")
    };
    let mut el = make();
    for one in inside {
        el = match one {
            Node::Text(text) => el.child(text.clone()),
            node => el.child(built(node)),
        };
    }
    el
}

fn node(told: &Value) -> Node {
    if let Some(text) = told["x"].as_str() {
        return Node::Text(text.to_owned().into());
    }
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let inside = told["k"]
        .as_array()
        .into_iter()
        .flatten()
        .map(node)
        .collect();
    if let Some(source) = told["svg"].as_str() {
        let source = source.to_owned();
        return Node::El(Box::new(move || svg(&source)), inside);
    }
    let mut sign = text(&told["t"]);
    for class in told["c"].as_array().into_iter().flatten() {
        sign.push('.');
        sign.push_str(class.as_str().unwrap_or_default());
    }
    let attributes: Vec<(String, String)> = told["a"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, value)| (name.clone(), text(value)))
        .collect();
    let style = text(&told["s"]);
    let make = move || {
        let mut el = el_of(&sign);
        for (name, value) in &attributes {
            el = el.attr(name, value);
        }
        match style.is_empty() {
            true => el,
            false => el.style(&style),
        }
    };
    Node::El(Box::new(make), inside)
}

fn faces() -> Faces {
    let known: RefCell<HashMap<String, Rc<Face>>> = RefCell::default();
    Rc::new(move |family: &str, cx: &App| {
        if let Some(face) = known.borrow().get(family) {
            return face.clone();
        }
        let first = family.split(',').next().unwrap_or_default();
        let own = SharedString::from(first.trim().trim_matches(['"', '\'']).to_owned());
        let features = FontFeatures(Arc::new(vec![("kern".to_owned(), 1)]));
        let text = cx.text_system();
        let font = text.resolve_font(&Font {
            family: own.clone(),
            features: features.clone(),
            fallbacks: None,
            weight: FontWeight(400.),
            style: FontStyle::Normal,
        });
        let em = px(1000.);
        let face = Rc::new(Face {
            family: own,
            fallbacks: FontFallbacks::from_fonts(vec!["Geist".into(), "Segoe UI".into()]),
            features,
            ascent: text.ascent(font, em) / em,
            descent: text.descent(font, em).abs() / em,
        });
        known.borrow_mut().insert(family.to_owned(), face.clone());
        face
    })
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let sheets = args.next().context("which sheets?")?;
    let fonts = args.next().context("which fonts?")?;
    let dump = args.next().context("which dump?")?;
    let frames: usize = args.next().map_or(Ok(400), |count| count.parse())?;
    let sources = ["app", "parts", "history", "made", "flows", "pixels"].map(|name| {
        std::fs::read_to_string(Path::new(&sheets).join(format!("{name}.css"))).unwrap_or_default()
    });
    let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
    let began = Instant::now();
    let sheet = Rc::new(Page::read(&sources));
    println!("reads the sheets in {:.2?}", began.elapsed());
    let mut files = Vec::new();
    for file in std::fs::read_dir(&fonts)? {
        let path = file?.path();
        if matches!(
            path.extension().and_then(|kind| kind.to_str()),
            Some("ttf" | "otf")
        ) {
            files.push(Cow::Owned(std::fs::read(path)?));
        }
    }
    let system = gpui_kit::platform::current_platform(false).text_system();
    let mut cx = HeadlessAppContext::with_platform(system, Arc::new(()), || Ok(None));
    cx.update(|cx| {
        gpui_kit::use_browser_layout();
        cx.text_system().add_fonts(files)
    })?;
    let told: Value = serde_json::from_slice(&std::fs::read(&dump)?)?;
    let root = node(&told["root"]);
    cx.update(|cx| Page::show(sheet, Rc::new(Own::default()), faces(), cx));
    let window = cx.open_window(size(px(1294.), px(860.)), |_, cx| cx.new(|_| Shown(root)))?;
    let window = AnyWindowHandle::from(window);
    cx.simulate_window_scale_factor_change(window, 1.5);
    let mut spent = Vec::new();
    for _ in 0..frames {
        let took = cx.update_window(window, |_, window, cx| {
            window.simulate_next_frame(cx);
            window.refresh();
            let began = Instant::now();
            window.draw(cx).clear(cx);
            began.elapsed()
        })?;
        spent.push(took.as_secs_f64() * 1000.);
    }
    println!("the first frame {:.2} ms", spent[0]);
    let mut later = spent.split_off(frames / 4);
    later.sort_by(f64::total_cmp);
    let at = |share: f64| later[((later.len() - 1) as f64 * share) as usize];
    println!("a frame {:.2} ms, 9 of 10 under {:.2}", at(0.5), at(0.9));
    Ok(())
}
