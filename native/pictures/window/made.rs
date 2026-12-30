//! A screen and a visual made with the kit (src/lib/kit) wear the window's look, and take on another as
//! they stand: neither opens again, and what is drawn in lines goes in steps once the window does.
use crate::{
    scenes::web::samples,
    window::{Stage, keep_zoom},
};
use agent_studio_native::{
    look::{self, HasLook},
    web::{Content, Named, PageEvent, Phase, Source, WebPage, web_view},
};
use anyhow::{Result, ensure};
use gpui_kit::{
    AnyView, App, AppContext as _, AsyncApp, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Window, div, px,
};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

const WINDOW: [f32; 2] = [1040., 1150.];
/// Has a screen tell the window that it opened, and what it draws with at each look it hears of.
const TELLS: &str = "<script>
  // Its line is there once the view has a size.
  const tell = () => {
    const line = document.querySelector('.k-line');
    if (!line) return setTimeout(tell, 50);
    const accent = getComputedStyle(document.documentElement).getPropertyValue('--k-accent');
    studio.save('drawn', [accent, line.getAttribute('d')]);
  };
  studio.save('opened', true);
  addEventListener('studio-theme', () => setTimeout(tell));
  tell();
</script>";

struct Made {
    screen: Entity<WebPage>,
    visual: Entity<WebPage>,
}

impl Render for Made {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let high = self.visual.read(cx).height();
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(cx.look().bg)
            .child(div().flex_1().w_full().child(web_view(&self.screen)))
            .child(div().h(high).mx(px(20.)).child(web_view(&self.visual)))
    }
}

pub async fn a_page_follows_the_look(
    say: &impl Fn(&str),
    scale: f32,
    cx: &mut AsyncApp,
) -> Result<()> {
    let read = |name: &str| std::fs::read_to_string(samples().join(name));
    let screen = Content::Screen {
        source: read("road.html")? + TELLS,
        screen: Named {
            id: "road".into(),
            title: "Road to 2.0".into(),
        },
        values: json!({}),
        shell: "powershell".into(),
    };
    let visual = Content::Visual {
        source: read("late.html")?,
    };
    let said: Rc<RefCell<Vec<Value>>> = Rc::default();
    let (hears, shown) = (said.clone(), Rc::new(RefCell::new(None)));
    let keeps = shown.clone();
    let view = move |_: &mut Window, cx: &mut App| -> AnyView {
        let view = cx.new(|cx| {
            let [screen, visual] = [screen, visual].map(|page| WebPage::new(Source::App(page), cx));
            cx.subscribe(&screen, move |_, page, event: &PageEvent, cx| {
                if let PageEvent::Screen(call) = event {
                    hears.borrow_mut().push(call.clone());
                    page.read(cx).answer(&call["id"], Ok(Value::Null));
                }
            })
            .detach();
            Made { screen, visual }
        });
        *keeps.borrow_mut() = Some(view.clone());
        view.into()
    };
    let stage = Stage::over(view, WINDOW, scale, cx).await?;
    let is_drawn = move |_: &mut Window, cx: &mut App| {
        let shown = shown.borrow();
        let made = shown.as_ref().expect("the window is open").read(cx);
        let mut pages = [&made.screen, &made.visual].into_iter();
        pages.all(|page| *page.read(cx).phase() == Phase::Shown)
    };
    stage.until("both pages", cx, is_drawn).await?;
    stage.rest(600, cx).await;
    let last = |key: &str| {
        let said = said.borrow();
        let of = said.iter().filter(|call| call["key"] == key);
        of.map(|call| call["value"].clone()).collect::<Vec<_>>()
    };
    let first = last("drawn").pop().unwrap_or_default();
    ensure!(first[0] == "#c4e88c", "its accent is {}", first[0]);
    let line = |drawn: &Value| drawn[1].as_str().unwrap_or_default().to_owned();
    ensure!(line(&first).contains('L'), "it draws {}", line(&first));
    let wears = |look: Value, cx: &mut AsyncApp| {
        cx.update(|cx| {
            look::wear(&look, cx);
            keep_zoom(scale, cx);
        });
    };
    wears(json!({ "game": 1, "dark": { "theme": "midnight" } }), cx);
    stage.rest(1200, cx).await;
    let then = last("drawn").pop().unwrap_or_default();
    ensure!(then[0] == "#7cc4ff", "then its accent is {}", then[0]);
    let steps = line(&then);
    ensure!(
        !steps.contains('L') && steps.contains('V'),
        "it draws {steps}"
    );
    ensure!(last("opened").len() == 1, "it opened again");
    // A picture of both, for whoever wants to look: the file it goes into.
    if let Some(file) = std::env::var_os("NATIVE_MADE") {
        let size = WINDOW.map(|length| (length * scale) as u32);
        stage.picture(size, cx).await?.save(file)?;
    }
    say("ok - pages made with the kit take on another look as they stand");
    wears(json!({}), cx);
    stage.close(cx).await;
    Ok(())
}
