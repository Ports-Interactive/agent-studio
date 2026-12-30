//! The small pictures of what no part of the window shows, by where the look keeps it and the value, in the order of
//! their names: the design's own (native/pictures/mock/page/studio.js), whose colors its sheets give them.

pub const PICTURES: [(&str, &str); 24] = [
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
        "motion/calm",
        r#"<circle class="b" cx="20" cy="22" r="4"/><circle class="b" cx="31" cy="22" r="5.5"/><circle class="a" cx="45" cy="22" r="7"/>"#,
    ),
    ("motion/off", r#"<circle class="b" cx="32" cy="22" r="7"/>"#),
];
