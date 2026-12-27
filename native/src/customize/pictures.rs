//! The small pictures of what can be chosen, by where the look keeps it and the value, in the order of their
//! names: the design's own (native/pictures/mock/page/studio.js), whose colors its sheets give them, and those of
//! what the window alone has.

pub const PICTURES: [(&str, &str); 98] = [
    (
        "chat.folds/end",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><path class="o" d="M9 10l3 2.6-3 2.6"/><rect class="l" x="16" y="11.5" width="22" height="2" rx="1"/><rect class="t" x="9" y="22" width="46" height="2" rx="1"/><rect class="t" x="9" y="29" width="36.800000000000004" height="2" rx="1"/>"#,
    ),
    (
        "chat.folds/never",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><path class="o" d="M11 6v32"/><rect class="a" x="9" y="8" width="4" height="4" rx="2"/><rect class="t" x="17" y="9" width="22" height="2" rx="1"/><rect class="b" x="17" y="12.5" width="36" height="4" rx="1"/><rect class="a" x="9" y="18" width="4" height="4" rx="2"/><rect class="t" x="17" y="19" width="22" height="2" rx="1"/><rect class="b" x="17" y="22.5" width="36" height="4" rx="1"/><rect class="a" x="9" y="28" width="4" height="4" rx="2"/><rect class="t" x="17" y="29" width="22" height="2" rx="1"/><rect class="b" x="17" y="32.5" width="36" height="4" rx="1"/>"#,
    ),
    (
        "chat.folds/steps",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><path class="o" d="M11 6v32"/><rect class="a" x="9" y="8" width="4" height="4" rx="2"/><rect class="l" x="17" y="9" width="22" height="2" rx="1"/><rect class="a" x="9" y="16" width="4" height="4" rx="2"/><rect class="l" x="17" y="17" width="28" height="2" rx="1"/><rect class="a" x="9" y="24" width="4" height="4" rx="2"/><rect class="t" x="17" y="25" width="20" height="2" rx="1"/><rect class="b" x="17" y="30" width="38" height="7" rx="2"/>"#,
    ),
    (
        "chat.live/card",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="7" y="8" width="50" height="28" rx="3"/><circle class="a" cx="13" cy="14" r="2.4"/><rect class="t" x="18" y="13" width="22" height="2" rx="1"/><rect class="l2" x="12" y="21" width="38" height="2" rx="1"/><rect class="l2" x="12" y="25.5" width="30.400000000000002" height="2" rx="1"/><rect class="l2" x="12" y="30" width="34.96" height="2" rx="1"/>"#,
    ),
    (
        "chat.live/line",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><circle class="a" cx="12" cy="22" r="2.6"/><rect class="t" x="18" y="21" width="30" height="2" rx="1"/>"#,
    ),
    (
        "chat.marks/name",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="t" x="8" y="10" width="18" height="2" rx="1"/><rect class="l" x="8" y="20" width="44" height="2" rx="1"/><rect class="l" x="8" y="26" width="35.2" height="2" rx="1"/><rect class="l" x="8" y="32" width="40.480000000000004" height="2" rx="1"/>"#,
    ),
    (
        "chat.marks/none",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="8" y="11" width="44" height="2" rx="1"/><rect class="l" x="8" y="17" width="35.2" height="2" rx="1"/><rect class="l" x="8" y="23" width="40.480000000000004" height="2" rx="1"/><rect class="l" x="8" y="29" width="30.799999999999997" height="2" rx="1"/>"#,
    ),
    (
        "chat.marks/print",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="a" x="8" y="9" width="6" height="6" rx="1.5"/><rect class="t" x="17" y="11" width="18" height="2" rx="1"/><rect class="l" x="8" y="21" width="44" height="2" rx="1"/><rect class="l" x="8" y="27" width="35.2" height="2" rx="1"/><rect class="l" x="8" y="33" width="40.480000000000004" height="2" rx="1"/>"#,
    ),
    (
        "chat.marks/tile",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="a" x="6" y="9" width="10" height="16" rx="2"/><rect class="t" x="20" y="10" width="18" height="2" rx="1"/><rect class="l" x="20" y="20" width="34" height="2" rx="1"/><rect class="l" x="20" y="26" width="27.200000000000003" height="2" rx="1"/><rect class="l" x="20" y="32" width="31.28" height="2" rx="1"/>"#,
    ),
    (
        "chat.mine/bubble",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="28" y="8" width="28" height="10" rx="4"/><rect class="l" x="8" y="25" width="34" height="2" rx="1"/><rect class="l" x="8" y="31" width="27.200000000000003" height="2" rx="1"/>"#,
    ),
    (
        "chat.mine/plain",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="t" x="8" y="10" width="30" height="2" rx="1"/><rect class="l" x="8" y="22" width="42" height="2" rx="1"/><rect class="l" x="8" y="28" width="33.6" height="2" rx="1"/><rect class="l" x="8" y="34" width="38.64" height="2" rx="1"/>"#,
    ),
    (
        "chat.thoughts/grouped",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="a" x="8" y="9" width="4" height="4" rx="1.5"/><rect class="l" x="15" y="10" width="16" height="2" rx="1"/><path class="o" d="M35 8.5l3 2.6-3 2.6"/><rect class="t" x="8" y="22" width="46" height="2" rx="1"/><rect class="t" x="8" y="29" width="36.800000000000004" height="2" rx="1"/>"#,
    ),
    (
        "chat.thoughts/hidden",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="t" x="8" y="13" width="46" height="2" rx="1"/><rect class="t" x="8" y="21" width="36.800000000000004" height="2" rx="1"/><rect class="t" x="8" y="29" width="42.32" height="2" rx="1"/>"#,
    ),
    (
        "chat.thoughts/plain",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="8" y="9" width="40" height="2" rx="1"/><rect class="l" x="8" y="15" width="32" height="2" rx="1"/><rect class="t" x="8" y="25" width="46" height="2" rx="1"/><rect class="t" x="8" y="32" width="36.800000000000004" height="2" rx="1"/>"#,
    ),
    (
        "chat.width/full",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="5" y="10" width="54" height="2" rx="1"/><rect class="l" x="5" y="17" width="43.2" height="2" rx="1"/><rect class="l" x="5" y="24" width="49.68" height="2" rx="1"/><rect class="l" x="5" y="31" width="37.8" height="2" rx="1"/>"#,
    ),
    (
        "chat.width/narrow",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="22" y="10" width="20" height="2" rx="1"/><rect class="l" x="22" y="17" width="16" height="2" rx="1"/><rect class="l" x="22" y="24" width="18.400000000000002" height="2" rx="1"/><rect class="l" x="22" y="31" width="14" height="2" rx="1"/>"#,
    ),
    (
        "chat.width/normal",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="16" y="10" width="32" height="2" rx="1"/><rect class="l" x="16" y="17" width="25.6" height="2" rx="1"/><rect class="l" x="16" y="24" width="29.44" height="2" rx="1"/><rect class="l" x="16" y="31" width="22.4" height="2" rx="1"/>"#,
    ),
    (
        "chat.width/wide",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="10" y="10" width="44" height="2" rx="1"/><rect class="l" x="10" y="17" width="35.2" height="2" rx="1"/><rect class="l" x="10" y="24" width="40.480000000000004" height="2" rx="1"/><rect class="l" x="10" y="31" width="30.799999999999997" height="2" rx="1"/>"#,
    ),
    (
        "chat.work/all",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="a" x="8" y="8" width="4" height="4" rx="1.5"/><rect class="t" x="15" y="9" width="24" height="2" rx="1"/><rect class="l" x="15" y="16" width="34" height="2" rx="1"/><rect class="l" x="15" y="22" width="27.200000000000003" height="2" rx="1"/><rect class="l" x="15" y="28" width="31.28" height="2" rx="1"/><rect class="l" x="15" y="34" width="23.799999999999997" height="2" rx="1"/>"#,
    ),
    (
        "chat.work/line",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="8" y="12" width="46" height="2" rx="1"/><rect class="l" x="8" y="20" width="36.800000000000004" height="2" rx="1"/><rect class="l" x="8" y="28" width="42.32" height="2" rx="1"/>"#,
    ),
    (
        "chat.work/read",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><path class="o" d="M11 6v32"/><rect class="a" x="9" y="9" width="4" height="4" rx="2"/><rect class="t" x="17" y="10" width="26" height="2" rx="1"/><rect class="b" x="17" y="15" width="38" height="8" rx="2"/><rect class="a" x="9" y="27" width="4" height="4" rx="2"/><rect class="t" x="17" y="28" width="20" height="2" rx="1"/><rect class="n" x="17" y="33" width="3.4" height="3.4" rx="0.6"/><rect class="n" x="22" y="33" width="3.4" height="3.4" rx="0.6"/><rect class="n" x="27" y="33" width="3.4" height="3.4" rx="0.6"/><rect class="n" x="32" y="33" width="3.4" height="3.4" rx="0.6"/><rect class="n" x="37" y="33" width="3.4" height="3.4" rx="0.6"/>"#,
    ),
    (
        "chat.work/steps",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="8" y="9" width="46" height="2" rx="1"/><rect class="a" x="8" y="17" width="4" height="4" rx="1.5"/><rect class="t" x="15" y="18" width="24" height="2" rx="1"/><rect class="l" x="8" y="27" width="40" height="2" rx="1"/><rect class="l" x="8" y="33" width="32" height="2" rx="1"/>"#,
    ),
    (
        "composer/card",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="9" y="18" width="46" height="16" rx="4"/><rect class="a" x="48" y="27" width="4" height="4" rx="1.5"/>"#,
    ),
    (
        "composer/line",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="t" x="2" y="27" width="60" height="1.4" rx="0"/><rect class="l" x="8" y="33" width="30" height="2" rx="1"/><rect class="a" x="52" y="32" width="4" height="4" rx="1.5"/>"#,
    ),
    (
        "composer/tall",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="9" y="10" width="46" height="26" rx="4"/><rect class="a" x="48" y="29" width="4" height="4" rx="1.5"/>"#,
    ),
    (
        "corners/round",
        r#"<path class="o" d="M10 40V16Q10 6 20 6h34"/>"#,
    ),
    (
        "corners/soft",
        r#"<path class="o" d="M10 40V26Q10 6 30 6h24"/>"#,
    ),
    ("corners/square", r#"<path class="o" d="M10 40V6h44"/>"#),
    (
        "corners/subtle",
        r#"<path class="o" d="M10 40V9q0-3 3-3h41"/>"#,
    ),
    (
        "density/compact",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="8" y="8" width="46" height="2" rx="1"/><rect class="l" x="8" y="13" width="36.800000000000004" height="2" rx="1"/><rect class="l" x="8" y="18" width="42.32" height="2" rx="1"/><rect class="l" x="8" y="23" width="32.199999999999996" height="2" rx="1"/><rect class="l" x="8" y="28" width="46" height="2" rx="1"/><rect class="l" x="8" y="33" width="36.800000000000004" height="2" rx="1"/>"#,
    ),
    (
        "density/normal",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="8" y="9" width="46" height="2" rx="1"/><rect class="l" x="8" y="17" width="36.800000000000004" height="2" rx="1"/><rect class="l" x="8" y="25" width="42.32" height="2" rx="1"/><rect class="l" x="8" y="33" width="32.199999999999996" height="2" rx="1"/>"#,
    ),
    (
        "density/roomy",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="8" y="11" width="46" height="2" rx="1"/><rect class="l" x="8" y="22" width="36.800000000000004" height="2" rx="1"/><rect class="l" x="8" y="33" width="42.32" height="2" rx="1"/>"#,
    ),
    (
        "do.answers/once",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="9" y="10" width="46" height="8" rx="2"/><rect class="a" x="9" y="22" width="46" height="8" rx="2"/>"#,
    ),
    (
        "do.answers/send",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="9" y="8" width="46" height="7" rx="2"/><rect class="fs" x="9" y="18" width="46" height="7" rx="2"/><rect class="a" x="9" y="30" width="16" height="7" rx="2"/>"#,
    ),
    (
        "do.away/new",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><path class="oa" d="M32 13v18M23 22h18"/>"#,
    ),
    (
        "do.away/next",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="fs" x="8" y="10" width="40" height="6" rx="2"/><rect class="a" x="8" y="20" width="40" height="6" rx="2"/><rect class="b" x="8" y="30" width="40" height="6" rx="2"/>"#,
    ),
    (
        "do.away/now",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="n" x="10" y="10" width="11" height="24" rx="2"/><rect class="b" x="24" y="10" width="11" height="15" rx="2"/><rect class="b" x="38" y="10" width="11" height="19" rx="2"/>"#,
    ),
    (
        "do.enter/line",
        r#"<rect class="fs" x="16" y="6" width="32" height="30" rx="6"/><path class="oa" d="M40 13v8H25M29 16l-5 5 5 5"/>"#,
    ),
    (
        "do.enter/send",
        r#"<rect class="fs" x="16" y="6" width="32" height="30" rx="6"/><path class="oa" d="M32 28V14M26 19l6-6 6 6"/>"#,
    ),
    (
        "do.follow/end",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="9" y="8" width="34" height="2" rx="1"/><rect class="l" x="9" y="15" width="27.200000000000003" height="2" rx="1"/><rect class="l" x="9" y="22" width="31.28" height="2" rx="1"/><rect class="a" x="9" y="30" width="34" height="6" rx="2"/><path class="oa" d="M54 33V13M50 17l4-4 4 4"/>"#,
    ),
    (
        "do.follow/off",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="9" y="9" width="46" height="2" rx="1"/><rect class="l" x="9" y="16" width="36.800000000000004" height="2" rx="1"/><rect class="l" x="9" y="23" width="42.32" height="2" rx="1"/><rect class="l" x="9" y="30" width="32.199999999999996" height="2" rx="1"/>"#,
    ),
    (
        "do.follow/page",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="9" y="7" width="34" height="2" rx="1"/><rect class="l" x="9" y="13" width="27.200000000000003" height="2" rx="1"/><rect class="fs" x="7" y="20" width="38" height="18" rx="3"/><rect class="t" x="11" y="25" width="28" height="2" rx="1"/><rect class="t" x="11" y="31" width="22.400000000000002" height="2" rx="1"/><path class="oa" d="M54 36V9M50 13l4-4 4 4"/>"#,
    ),
    (
        "do.pace/calm",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="9" y="9" width="46" height="6" rx="2"/><rect class="b" x="9" y="19" width="46" height="6" rx="2"/><rect class="a" x="9" y="29" width="46" height="6" rx="2"/>"#,
    ),
    (
        "do.pace/live",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="9" y="8" width="46" height="3" rx="1"/><rect class="b" x="9" y="13" width="46" height="3" rx="1"/><rect class="b" x="9" y="18" width="46" height="3" rx="1"/><rect class="b" x="9" y="23" width="46" height="3" rx="1"/><rect class="b" x="9" y="28" width="46" height="3" rx="1"/><rect class="a" x="9" y="33" width="46" height="3" rx="1"/>"#,
    ),
    (
        "do.panel/all",
        r#"<rect class="fs" x="4" y="6" width="26" height="32" rx="3"/><rect class="a" x="18" y="6" width="12" height="32" rx="3"/><rect class="fs" x="34" y="6" width="26" height="32" rx="3"/><rect class="a" x="48" y="6" width="12" height="32" rx="3"/>"#,
    ),
    (
        "do.panel/each",
        r#"<rect class="fs" x="4" y="6" width="26" height="32" rx="3"/><rect class="a" x="18" y="6" width="12" height="32" rx="3"/><rect class="fs" x="34" y="6" width="26" height="32" rx="3"/><rect class="l" x="38" y="13" width="16" height="2" rx="1"/><rect class="l" x="38" y="20" width="12.8" height="2" rx="1"/><rect class="l" x="38" y="27" width="14.72" height="2" rx="1"/>"#,
    ),
    (
        "do.row/own",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="s" x="2" y="2" width="60" height="9" rx="4"/><rect class="b" x="6" y="5" width="12" height="6" rx="2"/><rect class="b" x="20" y="5" width="12" height="6" rx="2"/><rect class="a" x="34" y="5" width="12" height="6" rx="2"/><rect class="l" x="8" y="18" width="40" height="2" rx="1"/><rect class="l" x="8" y="25" width="32" height="2" rx="1"/><rect class="l" x="8" y="32" width="36.800000000000004" height="2" rx="1"/>"#,
    ),
    (
        "do.row/passing",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="s" x="2" y="2" width="60" height="9" rx="4"/><rect class="b" x="6" y="5" width="12" height="6" rx="2"/><rect class="oa" x="21" y="6.5" width="13" height="3" rx="1"/><rect class="l" x="8" y="18" width="40" height="2" rx="1"/><rect class="l" x="8" y="25" width="32" height="2" rx="1"/><rect class="l" x="8" y="32" width="36.800000000000004" height="2" rx="1"/>"#,
    ),
    (
        "do.row/same",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="s" x="2" y="2" width="60" height="9" rx="4"/><rect class="a" x="6" y="5" width="16" height="6" rx="2"/><rect class="l" x="8" y="18" width="40" height="2" rx="1"/><rect class="l" x="8" y="25" width="32" height="2" rx="1"/><rect class="l" x="8" y="32" width="36.800000000000004" height="2" rx="1"/>"#,
    ),
    (
        "do.start/last",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="28" y="8" width="28" height="9" rx="4"/><rect class="l" x="8" y="23" width="38" height="2" rx="1"/><rect class="l" x="8" y="29" width="30.400000000000002" height="2" rx="1"/><rect class="l" x="8" y="35" width="34.96" height="2" rx="1"/>"#,
    ),
    (
        "do.start/new",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><path class="oa" d="M32 13v18M23 22h18"/>"#,
    ),
    (
        "do.start/now",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="n" x="10" y="10" width="11" height="24" rx="2"/><rect class="b" x="24" y="10" width="11" height="15" rx="2"/><rect class="b" x="38" y="10" width="11" height="19" rx="2"/>"#,
    ),
    (
        "do.working/after",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="a" x="9" y="9" width="46" height="9" rx="3"/><rect class="fs" x="9" y="23" width="46" height="9" rx="3"/><rect class="t" x="14" y="27" width="22" height="2" rx="1"/>"#,
    ),
    (
        "do.working/steer",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="a" x="9" y="9" width="46" height="9" rx="3"/><path class="o" d="M32 36V22M27 27l5-5 5 5"/>"#,
    ),
    (
        "engine/one",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="12" y="16" width="40" height="12" rx="5"/><rect class="a" x="16" y="19" width="6" height="6" rx="1.5"/><rect class="t" x="26" y="21" width="20" height="2" rx="1"/>"#,
    ),
    (
        "engine/two",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="6" y="16" width="26" height="12" rx="4"/><rect class="a" x="9" y="19" width="6" height="6" rx="1.5"/><rect class="b" x="35" y="16" width="23" height="12" rx="4"/>"#,
    ),
    (
        "frame/full",
        r#"<rect class="s" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="20" y="2" width="42" height="40" rx="0"/>"#,
    ),
    (
        "frame/inset",
        r#"<rect class="s" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="20" y="6" width="38" height="32" rx="4"/>"#,
    ),
    (
        "game/0",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="14" y="11" width="36" height="22" rx="8"/><circle class="a" cx="25" cy="22" r="5"/><rect class="t" x="34" y="21" width="11" height="2" rx="1"/>"#,
    ),
    (
        "game/1",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><path class="b" d="M20 11h24v2h4v2h2v14h-2v2h-4v2H20v-2h-4v-2h-2V15h2v-2h4z"/><path class="a" d="M23 17h4v2h2v2h2v4h-2v2h-2v2h-4v-2h-2v-2h-2v-4h2v-2h2z"/><rect class="t" x="34" y="21" width="11" height="2" rx="1"/>"#,
    ),
    (
        "limits/bars",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="6" y="14" width="8" height="2" rx="1"/><rect class="b" x="6" y="21" width="15" height="4" rx="2"/><rect class="a" x="6" y="21" width="8" height="4" rx="2"/><rect class="l" x="25" y="14" width="8" height="2" rx="1"/><rect class="b" x="25" y="21" width="15" height="4" rx="2"/><rect class="a" x="25" y="21" width="8" height="4" rx="2"/><rect class="l" x="44" y="14" width="8" height="2" rx="1"/><rect class="b" x="44" y="21" width="15" height="4" rx="2"/><rect class="a" x="44" y="21" width="8" height="4" rx="2"/>"#,
    ),
    (
        "limits/line",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="8" y="21" width="12" height="2.4" rx="1"/><rect class="a" x="8" y="21" width="6" height="2.4" rx="1"/><rect class="b" x="26" y="21" width="12" height="2.4" rx="1"/><rect class="a" x="26" y="21" width="6" height="2.4" rx="1"/><rect class="b" x="44" y="21" width="12" height="2.4" rx="1"/><rect class="a" x="44" y="21" width="6" height="2.4" rx="1"/>"#,
    ),
    (
        "limits/off",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/>"#,
    ),
    (
        "limits/ring",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><circle class="ro" cx="32" cy="22" r="9"/><path class="ra" d="M32 13a9 9 0 0 1 8 13"/>"#,
    ),
    (
        "lines/none",
        r#"<rect class="b" x="8" y="8" width="22" height="28" rx="3"/><rect class="b" x="34" y="8" width="22" height="28" rx="3"/>"#,
    ),
    (
        "lines/soft",
        r#"<rect class="fs" x="8" y="8" width="22" height="28" rx="3"/><rect class="fs" x="34" y="8" width="22" height="28" rx="3"/>"#,
    ),
    (
        "lines/strong",
        r#"<rect class="o" x="8" y="8" width="22" height="28" rx="3"/><rect class="o" x="34" y="8" width="22" height="28" rx="3"/>"#,
    ),
    (
        "meters/bars",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="8" y="8" width="40" height="2" rx="1"/><rect class="l" x="8" y="13.5" width="32" height="2" rx="1"/><rect class="l" x="8" y="20" width="6" height="2" rx="1"/><rect class="b" x="8" y="24.5" width="13" height="3" rx="1.5"/><rect class="a" x="8" y="24.5" width="5" height="3" rx="1.5"/><rect class="l" x="25" y="20" width="6" height="2" rx="1"/><rect class="b" x="25" y="24.5" width="13" height="3" rx="1.5"/><rect class="a" x="25" y="24.5" width="8" height="3" rx="1.5"/><rect class="l" x="42" y="20" width="6" height="2" rx="1"/><rect class="b" x="42" y="24.5" width="13" height="3" rx="1.5"/><rect class="a" x="42" y="24.5" width="3" height="3" rx="1.5"/><rect class="b" x="8" y="32" width="5.5" height="5.5" rx="1.5"/><rect class="b" x="49.5" y="32" width="5.5" height="5.5" rx="1.5"/>"#,
    ),
    (
        "meters/compact",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="8" y="8" width="40" height="2" rx="1"/><rect class="l" x="8" y="14" width="32" height="2" rx="1"/><rect class="b" x="8" y="25" width="3.4" height="11" rx="1"/><rect class="a" x="8" y="32" width="3.4" height="4" rx="1"/><rect class="b" x="13" y="25" width="3.4" height="11" rx="1"/><rect class="a" x="13" y="28" width="3.4" height="8" rx="1"/><rect class="b" x="18" y="25" width="3.4" height="11" rx="1"/><rect class="a" x="18" y="30.5" width="3.4" height="5.5" rx="1"/><rect class="b" x="30" y="29" width="6" height="6" rx="1.5"/><rect class="b" x="49" y="29" width="6" height="6" rx="1.5"/>"#,
    ),
    (
        "meters/row",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="8" y="8" width="40" height="2" rx="1"/><rect class="l" x="8" y="14" width="32" height="2" rx="1"/><rect class="l" x="7" y="28" width="5" height="2" rx="1"/><rect class="b" x="7" y="32.5" width="9" height="3" rx="1.5"/><rect class="a" x="7" y="32.5" width="4" height="3" rx="1.5"/><rect class="l" x="18.5" y="28" width="5" height="2" rx="1"/><rect class="b" x="18.5" y="32.5" width="9" height="3" rx="1.5"/><rect class="a" x="18.5" y="32.5" width="6" height="3" rx="1.5"/><rect class="l" x="30" y="28" width="5" height="2" rx="1"/><rect class="b" x="30" y="32.5" width="9" height="3" rx="1.5"/><rect class="a" x="30" y="32.5" width="2.5" height="3" rx="1.5"/><rect class="b" x="42.5" y="29.5" width="6" height="6" rx="1.5"/><rect class="b" x="51" y="29.5" width="6" height="6" rx="1.5"/>"#,
    ),
    (
        "motion/calm",
        r#"<circle class="b" cx="20" cy="22" r="4"/><circle class="b" cx="31" cy="22" r="5.5"/><circle class="a" cx="45" cy="22" r="7"/>"#,
    ),
    ("motion/off", r#"<circle class="b" cx="32" cy="22" r="7"/>"#),
    (
        "now.kind/columns",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="n" x="7" y="8" width="9" height="24" rx="2"/><rect class="b" x="21" y="8" width="9" height="16" rx="2"/><rect class="b" x="35" y="8" width="9" height="10" rx="2"/><rect class="b" x="49" y="8" width="9" height="18" rx="2"/>"#,
    ),
    (
        "now.kind/list",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="n" x="7" y="8" width="50" height="6" rx="2"/><rect class="b" x="7" y="17" width="50" height="6" rx="2"/><rect class="b" x="7" y="26" width="50" height="6" rx="2"/>"#,
    ),
    (
        "panel.at/bottom",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="a" x="2" y="28" width="60" height="14" rx="4"/><rect class="l" x="8" y="9" width="40" height="2" rx="1"/><rect class="l" x="8" y="16" width="32" height="2" rx="1"/>"#,
    ),
    (
        "panel.at/right",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="a" x="42" y="2" width="20" height="40" rx="4"/><rect class="l" x="8" y="12" width="28" height="2" rx="1"/><rect class="l" x="8" y="19" width="22.400000000000002" height="2" rx="1"/><rect class="l" x="8" y="26" width="25.76" height="2" rx="1"/>"#,
    ),
    (
        "row.fade/little",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="t" x="8" y="10" width="38" height="2.4" rx="1" opacity="0.7"/><rect class="t" x="8" y="21" width="46" height="2.4" rx="1"/><rect class="t" x="8" y="32" width="32" height="2.4" rx="1" opacity="0.7"/>"#,
    ),
    (
        "row.fade/lot",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="t" x="8" y="10" width="38" height="2.4" rx="1" opacity="0.25"/><rect class="t" x="8" y="21" width="46" height="2.4" rx="1"/><rect class="t" x="8" y="32" width="32" height="2.4" rx="1" opacity="0.25"/>"#,
    ),
    (
        "row.fade/medium",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="t" x="8" y="10" width="38" height="2.4" rx="1" opacity="0.45"/><rect class="t" x="8" y="21" width="46" height="2.4" rx="1"/><rect class="t" x="8" y="32" width="32" height="2.4" rx="1" opacity="0.45"/>"#,
    ),
    (
        "row.fade/off",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="t" x="8" y="10" width="38" height="2.4" rx="1"/><rect class="t" x="8" y="21" width="46" height="2.4" rx="1"/><rect class="t" x="8" y="32" width="32" height="2.4" rx="1"/>"#,
    ),
    (
        "row.lines/1",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="a" x="7" y="18" width="7" height="7" rx="1.5"/><rect class="l" x="18" y="20.5" width="36" height="2" rx="1"/>"#,
    ),
    (
        "row.lines/2",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="a" x="7" y="15" width="7" height="7" rx="1.5"/><rect class="t" x="18" y="15" width="36" height="2" rx="1"/><rect class="l" x="18" y="22" width="26" height="2" rx="1"/>"#,
    ),
    (
        "row.subs/all",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="t" x="8" y="9" width="40" height="2" rx="1"/><rect class="l" x="16" y="17" width="34" height="2" rx="1"/><rect class="l" x="16" y="23" width="27.200000000000003" height="2" rx="1"/><rect class="l" x="16" y="29" width="31.28" height="2" rx="1"/>"#,
    ),
    (
        "row.subs/chats",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="t" x="8" y="12" width="40" height="2" rx="1"/><rect class="l" x="16" y="21" width="34" height="2" rx="1"/>"#,
    ),
    (
        "row.subs/off",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="t" x="8" y="12" width="40" height="2" rx="1"/><rect class="t" x="8" y="22" width="34" height="2" rx="1"/>"#,
    ),
    (
        "side.at/left",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="a" x="2" y="2" width="19" height="40" rx="4"/><rect class="l" x="28" y="12" width="28" height="2" rx="1"/><rect class="l" x="28" y="19" width="22.400000000000002" height="2" rx="1"/><rect class="l" x="28" y="26" width="25.76" height="2" rx="1"/>"#,
    ),
    (
        "side.at/right",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="a" x="43" y="2" width="19" height="40" rx="4"/><rect class="l" x="8" y="12" width="28" height="2" rx="1"/><rect class="l" x="8" y="19" width="22.400000000000002" height="2" rx="1"/><rect class="l" x="8" y="26" width="25.76" height="2" rx="1"/>"#,
    ),
    (
        "side.find/field",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="b" x="8" y="16" width="48" height="11" rx="3"/><rect class="l" x="20" y="20.5" width="22" height="2" rx="1"/>"#,
    ),
    (
        "side.find/icon",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><circle class="o" cx="31" cy="20" r="6"/><path class="o" d="M36 25l6 6"/>"#,
    ),
    (
        "side.group/none",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="8" y="9" width="46" height="2" rx="1"/><rect class="l" x="8" y="15.5" width="36.800000000000004" height="2" rx="1"/><rect class="l" x="8" y="22" width="42.32" height="2" rx="1"/><rect class="l" x="8" y="28.5" width="32.199999999999996" height="2" rx="1"/><rect class="l" x="8" y="35" width="46" height="2" rx="1"/>"#,
    ),
    (
        "side.group/project",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="a" x="8" y="8" width="5" height="5" rx="1.5"/><rect class="l" x="16" y="9.5" width="20" height="2" rx="1"/><rect class="l" x="12" y="17" width="34" height="2" rx="1"/><rect class="l" x="12" y="23" width="27.200000000000003" height="2" rx="1"/><rect class="a" x="8" y="29" width="5" height="5" rx="1.5"/><rect class="l" x="16" y="30.5" width="20" height="2" rx="1"/>"#,
    ),
    (
        "side.group/state",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><circle class="n" cx="10" cy="11" r="3"/><rect class="l" x="16" y="10" width="32" height="2" rx="1"/><circle class="a" cx="10" cy="21" r="3"/><rect class="l" x="16" y="20" width="38" height="2" rx="1"/><circle class="b" cx="10" cy="31" r="3"/><rect class="l" x="16" y="30" width="26" height="2" rx="1"/>"#,
    ),
    (
        "side.kind/hidden",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="12" y="12" width="40" height="2" rx="1"/><rect class="l" x="12" y="19" width="32" height="2" rx="1"/><rect class="l" x="12" y="26" width="36.800000000000004" height="2" rx="1"/>"#,
    ),
    (
        "side.kind/list",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="s" x="2" y="2" width="20" height="40" rx="4"/><rect class="l" x="6" y="9" width="12" height="2" rx="1"/><rect class="l" x="6" y="15" width="9.600000000000001" height="2" rx="1"/><rect class="l" x="6" y="21" width="11.040000000000001" height="2" rx="1"/><rect class="l" x="6" y="27" width="8.399999999999999" height="2" rx="1"/><rect class="l" x="6" y="33" width="12" height="2" rx="1"/>"#,
    ),
    (
        "side.kind/rail",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="s" x="2" y="2" width="9" height="40" rx="4"/><rect class="b" x="4.5" y="9" width="4" height="4" rx="1.5"/><rect class="b" x="4.5" y="16" width="4" height="4" rx="1.5"/><rect class="b" x="4.5" y="23" width="4" height="4" rx="1.5"/><rect class="b" x="4.5" y="30" width="4" height="4" rx="1.5"/>"#,
    ),
    (
        "side.past/both",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="8" y="8" width="24" height="2" rx="1"/><rect class="a" x="12" y="14" width="4" height="4" rx="1.5"/><rect class="t" x="19" y="15" width="18" height="2" rx="1"/><rect class="l" x="16" y="21" width="34" height="2" rx="1"/><rect class="a" x="12" y="27" width="4" height="4" rx="1.5"/><rect class="t" x="19" y="28" width="14" height="2" rx="1"/><rect class="l" x="16" y="34" width="30" height="2" rx="1"/>"#,
    ),
    (
        "side.past/folder",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="a" x="8" y="8" width="5" height="5" rx="1.5"/><rect class="t" x="16" y="9.5" width="20" height="2" rx="1"/><rect class="l" x="12" y="17" width="38" height="2" rx="1"/><rect class="l" x="12" y="23" width="30.400000000000002" height="2" rx="1"/><rect class="a" x="8" y="29" width="5" height="5" rx="1.5"/><rect class="t" x="16" y="30.5" width="16" height="2" rx="1"/>"#,
    ),
    (
        "side.past/session",
        r#"<rect class="f" x="2" y="2" width="60" height="40" rx="4"/><rect class="l" x="8" y="9" width="24" height="2" rx="1"/><rect class="t" x="12" y="15" width="40" height="2" rx="1"/><rect class="t" x="12" y="20.5" width="32" height="2" rx="1"/><rect class="l" x="8" y="28" width="20" height="2" rx="1"/><rect class="t" x="12" y="34" width="36" height="2" rx="1"/>"#,
    ),
];
