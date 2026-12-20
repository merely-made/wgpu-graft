use std::{path::PathBuf, time::Duration};

use crate::{DiagnosticGpuSync, ImportedTexture};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServoProducerError {
    Spawn(String),
    Busy(String),
    Unsupported(String),
    Frame(String),
    Navigation(String),
    Input(String),
    Config(String),
}

impl std::fmt::Display for ServoProducerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (kind, detail) = match self {
            Self::Spawn(d) => ("spawn failed", d),
            Self::Busy(d) => ("busy", d),
            Self::Unsupported(d) => ("unsupported", d),
            Self::Frame(d) => ("frame acquisition failed", d),
            Self::Navigation(d) => ("navigation failed", d),
            Self::Input(d) => ("input failed", d),
            Self::Config(d) => ("invalid configuration", d),
        };
        write!(f, "{kind}: {detail}")
    }
}

impl std::error::Error for ServoProducerError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A11yFocusPolicy {
    Upstream,
    DocumentRoot,
}

impl A11yFocusPolicy {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Upstream => "upstream",
            Self::DocumentRoot => "document-root",
        }
    }

    pub fn parse(value: Option<&str>) -> Result<Self, ServoProducerError> {
        match value {
            None | Some("document-root") => Ok(Self::DocumentRoot),
            Some("upstream") => Ok(Self::Upstream),
            Some(other) => Err(ServoProducerError::Config(format!(
                "accessibility focus policy must be upstream or document-root, got {other:?}"
            ))),
        }
    }

    pub(super) fn project(self, update: &mut servo::accesskit::TreeUpdate) {
        if self == Self::DocumentRoot {
            if let Some(tree) = &update.tree {
                update.focus = tree.root;
            }
        }
    }
}

pub fn parse_gpu_sync(
    mode: &str,
    timeout: Duration,
) -> Result<DiagnosticGpuSync, ServoProducerError> {
    match mode {
        "existing" => Ok(DiagnosticGpuSync::Existing),
        "producer" => Ok(DiagnosticGpuSync::ProducerCompletion),
        "normalization" => Ok(DiagnosticGpuSync::NormalizationCompletion { timeout }),
        "both" => Ok(DiagnosticGpuSync::Both { timeout }),
        _ => Err(ServoProducerError::Config(
            "GPU sync must be existing, producer, normalization or both".into(),
        )),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServoProducerConfig {
    pub profile_name: String,
    pub profile_dir: PathBuf,
    pub a11y_focus: A11yFocusPolicy,
    pub gpu_sync: DiagnosticGpuSync,
}

impl ServoProducerConfig {
    #[must_use]
    pub fn new(profile_name: impl Into<String>, profile_dir: impl Into<PathBuf>) -> Self {
        Self {
            profile_name: profile_name.into(),
            profile_dir: profile_dir.into(),
            a11y_focus: A11yFocusPolicy::DocumentRoot,
            gpu_sync: DiagnosticGpuSync::Existing,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServoViewRequest {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug)]
pub struct ServoImportedFrame {
    pub imported: ImportedTexture,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub resource_epoch: u64,
}

#[derive(Debug)]
pub enum ServoFramePayload {
    Imported(ServoImportedFrame),
    #[cfg(target_os = "linux")]
    DmaBuf(crate::NeutralNativeFrame),
}

#[derive(Debug)]
pub struct ServoFrame {
    pub payload: ServoFramePayload,
    pub width: u32,
    pub height: u32,
    pub resource_epoch: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServoMouseButton {
    Left,
    Middle,
    Right,
    Back,
    Forward,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ServoMouseKind {
    Moved,
    Button {
        button: ServoMouseButton,
        pressed: bool,
    },
    ScrollPixels {
        dx: f32,
        dy: f32,
    },
    ScrollLines {
        dx: f32,
        dy: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ServoMouseEvent {
    pub x: f32,
    pub y: f32,
    pub kind: ServoMouseKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ServoModifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServoKeyEvent {
    pub key_code: u32,
    pub modifiers: ServoModifiers,
    pub pressed: bool,
    pub text: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServoCursor {
    Default,
    Pointer,
    Text,
    Grab,
    Grabbing,
    Crosshair,
    Move,
    ResizeNs,
    ResizeEw,
    ResizeNesw,
    ResizeNwse,
    NotAllowed,
    Hidden,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServoEvent {
    AddressChanged { url: String },
    TitleChanged { title: String },
    NavigationStarted { url: String },
    NavigationCommitted { url: String },
    NavigationFinished { url: String, title: Option<String> },
    NavigationFailed { url: String, reason: String },
    NavigationStopped { url: String },
}
