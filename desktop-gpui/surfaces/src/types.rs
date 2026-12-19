//! One web-only part of a conversation. Identity and placement belong to GPUI.
//! Source never enters the privileged page or a URL.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Key {
    pub chat: String,
    pub id: String,
}
impl Key {
    pub fn new(chat: impl Into<String>, id: impl Into<String>) -> Self {
        Self {
            chat: chat.into(),
            id: id.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}
impl Rect {
    pub(crate) fn crop(self, other: Rect) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self
            .x
            .saturating_add(self.width)
            .min(other.x.saturating_add(other.width));
        let bottom = self
            .y
            .saturating_add(self.height)
            .min(other.y.saturating_add(other.height));
        (right > x && bottom > y).then(|| Self {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }
}

/// Position in logical desktop pixels or browser CSS pixels. An optional clip
/// constrains only the visible part, without reflowing a scrolled child.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bounds {
    pub(crate) content: Rect,
    pub(crate) clip: Option<Rect>,
    bottom_radius: i32,
}
impl Bounds {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            content: Rect {
                x,
                y,
                width,
                height,
            },
            clip: None,
            bottom_radius: 0,
        }
    }
    /// Match the inside edge of a rounded document modal. The size and
    /// scrolling coordinate space of the page are unchanged.
    pub fn rounded_bottom(mut self, radius: i32) -> Self {
        self.bottom_radius = radius.max(0);
        self
    }
    /// A viewport mask may remove one or both corners. Don't move those
    /// corners up the document or crop a control halfway through the page.
    pub fn bottom_radius(self) -> i32 {
        let Some(clip) = self.visible() else { return 0 };
        if clip.x != self.content.x
            || clip.width != self.content.width
            || clip.y.saturating_add(clip.height)
                != self.content.y.saturating_add(self.content.height)
        {
            return 0;
        }
        self.bottom_radius.min(clip.width / 2).min(clip.height / 2)
    }
    pub fn clipped_to(mut self, clip: Bounds) -> Self {
        self.clip = Some(clip.visible().unwrap_or(Rect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        }));
        self
    }
    pub(crate) fn visible(self) -> Option<Rect> {
        self.content.crop(self.clip.unwrap_or(self.content))
    }
    pub fn visible_rect(self) -> Option<(i32, i32, i32, i32)> {
        self.visible()
            .map(|rect| (rect.x, rect.y, rect.width, rect.height))
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

/// A device choice shared by the interactive scenes in this window. Fallback
/// pictures always use Studio lighting, independent of the operator's setting.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Lighting {
    #[default]
    Studio,
    Flat,
    Realistic,
}

/// Match frame-look.ts. Colors are CSS declarations and rules contain the
/// font-face and typography rules selected in Settings. No HTML is accepted.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Look {
    pub theme: Theme,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colors: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rules: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
}
impl Look {
    pub fn light() -> Self {
        Self {
            theme: Theme::Light,
            ..Default::default()
        }
    }
    pub fn dark() -> Self {
        Self::default()
    }
    pub(crate) fn valid(&self) -> bool {
        self.scale.is_none_or(|s| s.is_finite() && s > 0.)
            && [self.colors.as_ref(), self.rules.as_ref()]
                .into_iter()
                .flatten()
                .all(|s| !s.contains(['<', '\0']))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Scroll {
    pub path: Vec<usize>,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct File {
    pub index: usize,
    pub name: String,
    pub media_type: String,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub run_id: String,
    pub tool_id: String,
    pub files: Vec<File>,
    #[serde(default)]
    pub compare: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}

impl Group {
    pub fn valid_source(run: &str, tool: &str) -> bool {
        uuid(run) && !tool.trim().is_empty() && !tool.chars().any(char::is_control)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Kind {
    Image,
    Model,
    Table,
    Document,
    Video,
    Audio,
    Unknown,
}
impl File {
    pub fn kind(&self) -> Kind {
        match self.media_type.as_str() {
            "image/png" | "image/jpeg" | "image/gif" | "image/webp" => Kind::Image,
            "model/gltf-binary" | "model/gltf+json" | "model/obj" | "model/stl" | "model/fbx" => {
                Kind::Model
            }
            "text/csv"
            | "text/tab-separated-values"
            | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            | "application/vnd.ms-excel.sheet.macroEnabled.12" => Kind::Table,
            "text/markdown" => Kind::Document,
            "video/mp4" | "video/webm" | "video/quicktime" => Kind::Video,
            "audio/mpeg" | "audio/mp4" | "audio/aac" | "audio/wav" | "audio/flac" | "audio/ogg"
            | "audio/webm" => Kind::Audio,
            _ => Kind::Unknown,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Screen {
    pub id: String,
    pub title: String,
    pub html: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_id: Option<String>,
}

#[cfg(windows)]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RenderModel {
    #[serde(skip_serializing)]
    pub(crate) run_id: String,
    #[serde(skip_serializing)]
    pub(crate) tool_id: String,
    #[serde(skip_serializing)]
    pub(crate) index: usize,
    pub(crate) format: String,
}

/// A saved screen's action and MCP declarations remain on its host. The web
/// document sees only its HTML, title, id and saved values.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Content {
    Artifact {
        source: Arc<str>,
    },
    Visual {
        source: Arc<str>,
    },
    Screen {
        #[serde(skip)]
        environment: String,
        #[serde(flatten)]
        detail: Screen,
        #[serde(serialize_with = "crate::screen_values::write")]
        values: Value,
        shell: String,
    },
    Published {
        #[serde(skip)]
        account: String,
        url: String,
    },
    #[cfg(windows)]
    #[doc(hidden)]
    Render {
        #[serde(skip)]
        environment: String,
        #[serde(flatten)]
        model: RenderModel,
    },
    Files {
        #[serde(skip)]
        environment: String,
        group: Group,
        selected: usize,
        inline: bool,
        /// Offset and total in the conversation. Other groups, their account
        /// identifiers and host locations stay out of the renderer.
        #[serde(skip_serializing_if = "Option::is_none")]
        sequence: Option<[usize; 2]>,
    },
}

impl Content {
    /// GPUI and the browser must agree whether opening this content starts
    /// another load. Saved values evolve inside a mounted Screen independently
    /// of the last snapshot received from storage.
    pub fn same_page(&self, next: &Self) -> bool {
        match (self, next) {
            (Self::Artifact { source: a }, Self::Artifact { source: b })
            | (Self::Visual { source: a }, Self::Visual { source: b }) => {
                Arc::ptr_eq(a, b) || a == b
            }
            (
                Self::Screen {
                    environment,
                    detail,
                    shell,
                    ..
                },
                Self::Screen {
                    environment: e,
                    detail: d,
                    shell: s,
                    ..
                },
            ) => environment == e && detail == d && shell == s,
            _ => self == next,
        }
    }
    pub(crate) fn background(&self) -> bool {
        #[cfg(windows)]
        {
            matches!(self, Self::Render { .. })
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
    #[cfg(windows)]
    pub(crate) fn render(environment: String, args: Value) -> Result<Self, String> {
        let model: RenderModel =
            serde_json::from_value(args).map_err(|_| "Invalid model request")?;
        if environment.is_empty()
            || !uuid(&model.run_id)
            || model.tool_id.trim().is_empty()
            || model.tool_id.chars().any(char::is_control)
            || !matches!(
                model.format.as_str(),
                "glb" | "gltf" | "obj" | "fbx" | "stl"
            )
        {
            return Err("Invalid model request".into());
        }
        Ok(Self::Render { environment, model })
    }
    pub fn artifact(source: impl Into<Arc<str>>) -> Self {
        Self::Artifact {
            source: source.into(),
        }
    }
    pub fn visual(source: impl Into<Arc<str>>) -> Self {
        Self::Visual {
            source: source.into(),
        }
    }
    pub fn published(account: impl Into<String>, url: impl Into<String>) -> Self {
        Self::Published {
            account: account.into(),
            url: url.into(),
        }
    }
    /// Supply the JSON from manage_screen read, and the values object from load.
    pub fn screen(
        environment: impl Into<String>,
        detail: Value,
        values: Value,
        shell: impl Into<String>,
    ) -> Result<Self, String> {
        let detail: Screen = serde_json::from_value(detail).map_err(|_| "Invalid saved screen")?;
        let page = Self::Screen {
            environment: environment.into(),
            detail,
            values,
            shell: shell.into(),
        };
        page.validate()?;
        Ok(page)
    }
    /// group is one sentFiles record. selected names its position in that
    /// group's files array, not the per-kind index used by storage.
    pub fn files(
        environment: impl Into<String>,
        group: Value,
        selected: usize,
    ) -> Result<Self, String> {
        let group = serde_json::from_value(group).map_err(|_| "Invalid sent files")?;
        let files = Self::Files {
            environment: environment.into(),
            group,
            selected,
            inline: false,
            sequence: None,
        };
        files.validate()?;
        Ok(files)
    }
    pub fn compare(environment: impl Into<String>, group: Value) -> Result<Self, String> {
        let mut group: Group = serde_json::from_value(group).map_err(|_| "Invalid comparison")?;
        group.compare = true;
        let files = Self::Files {
            environment: environment.into(),
            group,
            selected: 0,
            inline: false,
            sequence: None,
        };
        files.validate()?;
        Ok(files)
    }
    /// Only a comparison or a single media file may also be embedded in a reply.
    /// The renderer never receives records for unrelated cards.
    pub fn card(environment: &str, group: Group) -> Result<Self, String> {
        let content = Self::Files {
            environment: environment.to_owned(),
            group,
            selected: 0,
            sequence: None,
            inline: true,
        };
        content.validate()?;
        Ok(content)
    }
    pub(crate) fn contains_models(&self) -> bool {
        matches!(self, Self::Files{group,..} if group.files.iter().any(|file|file.kind()==Kind::Model))
    }
    pub(crate) fn audio(&self) -> bool {
        matches!(self, Self::Files { group, selected, .. } if group.files[*selected].kind() == Kind::Audio)
    }
    pub(crate) fn has_model(&self) -> bool {
        matches!(self, Self::Files{ group, selected, .. } if
            if group.compare { group.files.iter().any(|file| file.kind()==Kind::Model) }
            else { group.files[*selected].kind() == Kind::Model })
    }
    pub fn can_embed(&self) -> bool {
        matches!(self, Self::Files { group, .. } if group.compare ||
            matches!(&group.files[..], [file] if matches!(file.kind(),Kind::Model|Kind::Audio|Kind::Video)))
    }
    pub fn inline(&self) -> bool {
        matches!(self, Self::Files { inline: true, .. })
    }
    /// A change of presentation preserves the mounted player, WebGL context,
    /// gesture state and comparison mode. Record identity and bytes still match.
    pub fn same_card(&self, next: &Self) -> bool {
        match (self, next) {
            (
                Self::Files {
                    environment,
                    group,
                    selected,
                    ..
                },
                Self::Files {
                    environment: e,
                    group: g,
                    selected: s,
                    ..
                },
            ) => self.can_embed() && environment == e && group == g && selected == s,
            _ => false,
        }
    }
    pub fn in_sequence(mut self, first: usize, total: usize) -> Result<Self, String> {
        let Self::Files {
            sequence, inline, ..
        } = &mut self
        else {
            return Err("Only files have a position.".into());
        };
        *inline = false;
        *sequence = Some([first, total]);
        self.validate()?;
        Ok(self)
    }

    pub(crate) fn at_group_edge(&self, forward: bool) -> bool {
        let Self::Files {
            group,
            selected,
            sequence: Some([first, total]),
            ..
        } = self
        else {
            return false;
        };
        let width = if group.compare { 1 } else { group.files.len() };
        if forward {
            *selected + 1 == width && *first + width < *total
        } else {
            *selected == 0 && *first > 0
        }
    }
    pub(crate) fn validate(&self) -> Result<(), String> {
        match self {
            Self::Artifact { source } | Self::Visual { source } if !source.is_empty() => Ok(()),
            Self::Screen {
                environment,
                detail,
                values,
                shell,
            } if !environment.is_empty()
                && uuid(&detail.id)
                && !detail.html.is_empty()
                && detail
                    .environment_id
                    .as_ref()
                    .is_none_or(|id| id == environment)
                && crate::screen_values::valid(values)
                && matches!(shell.as_str(), "powershell" | "bash") =>
            {
                Ok(())
            }
            Self::Published { account, url } if uuid(account) && published(url) => Ok(()),
            Self::Files {
                environment,
                group,
                selected,
                sequence,
                inline,
            } if !environment.is_empty()
                && (!inline || self.can_embed() && sequence.is_none())
                && sequence.is_none_or(|[start, total]| {
                    let count = if group.compare { 1 } else { group.files.len() };
                    start.checked_add(count).is_some_and(|end| end <= total)
                })
                && (!group.compare || *selected == 0)
                && Group::valid_source(&group.run_id, &group.tool_id)
                && *selected < group.files.len()
                && (!group.compare
                    || (group.files.len() >= 2
                        && group
                            .files
                            .iter()
                            .all(|file| matches!(file.kind(), Kind::Image | Kind::Model)))) =>
            {
                Ok(())
            }
            _ => Err("Invalid embedded content".into()),
        }
    }
    pub(crate) fn label(&self) -> &str {
        match self {
            Self::Artifact { .. } => "Artifact preview",
            Self::Visual { .. } => "Interactive visualization",
            Self::Screen { detail, .. } => &detail.title,
            Self::Files {
                group, selected, ..
            } if !group.compare => &group.files[*selected].name,
            Self::Files { .. } => "Compare files",
            Self::Published { .. } => "Claude artifact",
            #[cfg(windows)]
            Self::Render { .. } => "Model views",
        }
    }
}

pub(crate) fn uuid(value: &str) -> bool {
    Uuid::parse_str(value).is_ok_and(|id| id.hyphenated().to_string().eq_ignore_ascii_case(value))
}
pub fn published(value: &str) -> bool {
    if let Some(slug) = value.strip_prefix("https://claude.ai/artifact/") {
        return slug.len() == 22
            && slug
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() && !b"0OIl".contains(&b));
    }
    value
        .strip_prefix("https://claude.ai/code/artifact/")
        .is_some_and(|s| uuid(s) && !s.bytes().any(|c| c.is_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adjacent_groups_require_a_real_boundary_and_count_comparisons_once() {
        let file = serde_json::json!({"name":"A","index":0,"mediaType":"image/png","bytes":8});
        let group = serde_json::json!({"runId":Uuid::new_v4().to_string(),"toolId":"files","files":[file,file]});
        let first = Content::files("A", group.clone(), 0).unwrap();
        assert!(!first.at_group_edge(true));
        assert!(!first.at_group_edge(false));
        assert!(first.clone().in_sequence(usize::MAX, usize::MAX).is_err());
        assert!(first.clone().in_sequence(1, 2).is_err());
        let first = first.in_sequence(1, 5).unwrap();
        assert!(!first.at_group_edge(true));
        assert!(first.at_group_edge(false));
        let last = Content::files("A", group.clone(), 1)
            .unwrap()
            .in_sequence(0, 3)
            .unwrap();
        assert!(last.at_group_edge(true));
        assert!(!last.at_group_edge(false));
        let compare = Content::compare("A", group).unwrap();
        let middle = compare.clone().in_sequence(1, 3).unwrap();
        assert!(middle.at_group_edge(true) && middle.at_group_edge(false));
        let end = compare.in_sequence(1, 2).unwrap();
        assert!(!end.at_group_edge(true));
        assert!(end.at_group_edge(false));
    }

    #[test]
    fn clipping_respects_the_content_size_and_window_coordinates() {
        let bounds = Bounds::new(60, -40, 400, 200).clipped_to(Bounds::new(70, 20, 600, 400));
        assert_eq!(bounds.visible_rect(), Some((70, 20, 390, 140)));
        assert_eq!(bounds.content.height, 200);
        assert_eq!(
            bounds
                .clipped_to(Bounds::new(0, 200, 20, 80))
                .visible_rect(),
            None
        );
        assert_eq!(Bounds::new(0, 0, -1, 50).visible_rect(), None);
    }

    #[test]
    fn rounding_applies_only_to_the_visible_lower_edge_and_clears_on_docking() {
        let flat = Bounds::new(6, 120, 390, 240);
        let modal = flat.rounded_bottom(11);
        assert_eq!(modal.visible_rect(), flat.visible_rect());
        assert_ne!(modal, flat);
        assert_eq!(modal.bottom_radius(), 11);
        assert_eq!(modal.rounded_bottom(0), flat);
        assert_eq!(modal.rounded_bottom(-2), flat);
        assert_eq!(modal.rounded_bottom(i32::MAX).bottom_radius(), 120);
        assert_eq!(
            modal
                .clipped_to(Bounds::new(0, 134, 400, 300))
                .bottom_radius(),
            11
        );
        assert_eq!(
            modal
                .clipped_to(Bounds::new(0, 134, 400, 120))
                .bottom_radius(),
            0
        );
        assert_eq!(
            modal
                .clipped_to(Bounds::new(9, 0, 400, 500))
                .bottom_radius(),
            0
        );
        assert_eq!(
            modal
                .clipped_to(Bounds::new(0, 360, 400, 500))
                .bottom_radius(),
            0
        );
    }

    #[test]
    fn private_pages_only_accept_the_exact_claude_artifact_hosts_and_identifiers() {
        let id = Uuid::new_v4().to_string();
        assert!(published(&format!("https://claude.ai/code/artifact/{id}")));
        assert!(published(
            "https://claude.ai/artifact/123456789ABCDEFGHJKLMN"
        ));
        for url in [
            "https://claude.ai/",
            "https://claude.ai/code/artifact/E20E4677-8A48-4023-8673-A1D27E91C502",
            "https://claude.ai.example.com/artifact/123456789ABCDEFGHJKLMN",
            "https://claude.ai/artifact/123456789ABCDEFGHJKLMN?key=1",
            "file:///tmp/demo",
        ] {
            assert!(!published(url));
        }
        assert!(
            Content::published(
                "../other",
                "https://claude.ai/artifact/123456789ABCDEFGHJKLMN"
            )
            .validate()
            .is_err()
        );
    }
}
