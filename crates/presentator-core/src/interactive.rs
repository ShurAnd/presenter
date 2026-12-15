#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HyperlinkTrigger {
    Click,
    Hover,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct TextFragmentIdentity {
    pub paragraph_index: u32,
    pub run_index: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct HyperlinkActionIdentity {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relationship_id: Option<String>,
    pub action: String,
    pub trigger: HyperlinkTrigger,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<TextFragmentIdentity>,
    pub occurrence: u32,
}

/// Shape.Id уникален только внутри слайда. SHA связывает identity с неизменным
/// содержимым, а slide_id отличает одинаковые Shape.Id на разных слайдах.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct InteractiveRegionId {
    pub presentation_sha256: String,
    pub slide_id: u32,
    pub slide_number: u32,
    pub shape_id: u32,
    pub action: HyperlinkActionIdentity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalLinkKind {
    Http,
    LocalFile,
    NetworkPath,
    ExternalPresentation,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HyperlinkTarget {
    Slide { slide_id: u32, slide_number: u32 },
    FirstSlide,
    LastSlide,
    NextSlide,
    PreviousSlide,
    LastViewedSlide,
    External { target: String, classification: ExternalLinkKind },
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InteractiveRegion {
    pub id: InteractiveRegionId,
    pub target: HyperlinkTarget,
    /// Только для сопоставления DOM с document order; runtime identity выше.
    pub source_shape_index: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct TriggerIdentity {
    pub presentation_sha256: String,
    pub slide_id: u32,
    pub slide_number: u32,
    pub shape_id: u32,
    pub sequence_id: u32,
    pub group_index: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerVisibility {
    Reveal,
    Hide,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TriggerEffect {
    pub effect_id: u32,
    pub target_shape_id: u32,
    pub preset_class: String,
    pub preset_id: Option<u32>,
    pub visibility: TriggerVisibility,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InteractiveTrigger {
    pub id: TriggerIdentity,
    /// Только для conservative DOM mapping, не для Fleet authorization.
    pub source_shape_index: u32,
    pub restartable: bool,
    pub source_initially_hidden: bool,
    pub effects: Vec<TriggerEffect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SlideIdentity {
    pub id: u32,
    pub number: u32,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct MediaIdentity {
    pub presentation_sha256: String,
    pub slide_id: u32,
    pub slide_number: u32,
    pub shape_id: u32,
    pub relationship_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_id: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbeddedMediaKind {
    Video,
    Audio,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbeddedMediaStartMode {
    Auto,
    Click,
    Sequence,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EmbeddedMedia {
    pub id: MediaIdentity,
    pub kind: EmbeddedMediaKind,
    pub start_mode: EmbeddedMediaStartMode,
    /// Только для conservative DOM mapping, не для Fleet authorization.
    pub source_shape_index: u32,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_relationship_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<u32>,
}

impl MediaIdentity {
    pub fn bind_material(&mut self, sha256: &str) {
        self.presentation_sha256 = sha256.to_ascii_lowercase();
    }

    pub fn is_valid(&self) -> bool {
        self.presentation_sha256.len() == 64
            && self
                .presentation_sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
            && self.slide_id > 0
            && self.slide_number > 0
            && self.shape_id > 0
            && !self.relationship_id.is_empty()
            && self.relationship_id.len() <= 128
            && self.action_id != Some(0)
    }
}

impl TriggerIdentity {
    pub fn bind_material(&mut self, sha256: &str) {
        self.presentation_sha256 = sha256.to_ascii_lowercase();
    }

    pub fn is_valid(&self) -> bool {
        self.presentation_sha256.len() == 64
            && self
                .presentation_sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
            && self.slide_id > 0
            && self.slide_number > 0
            && self.shape_id > 0
            && self.sequence_id > 0
    }
}

impl InteractiveRegionId {
    pub fn bind_material(&mut self, sha256: &str) {
        self.presentation_sha256 = sha256.to_ascii_lowercase();
    }

    pub fn is_valid(&self) -> bool {
        self.presentation_sha256.len() == 64
            && self
                .presentation_sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
            && self.slide_id > 0
            && self.slide_number > 0
            && self.shape_id > 0
            && self.action.action.len() <= 512
            && self
                .action
                .relationship_id
                .as_ref()
                .is_none_or(|id| !id.is_empty() && id.len() <= 128)
    }
}
