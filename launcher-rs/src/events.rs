//! What the installation reports to the interface (same steps as the Electron install panel).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Java,
    Neoforge,
    Minecraft,
    Modpack,
    Files,
    Launch,
    Done,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub step: Step,
    /// French sentence shown to the player, e.g. "Téléchargement des librairies..."
    pub text: String,
    /// 0..1, or None when unknown (indeterminate bar)
    pub progress: Option<f32>,
    /// Second line: progress::describe() of the download, or the NeoForge installer's last log line
    pub detail: Option<String>,
}

impl Status {
    pub fn new(step: Step, text: impl Into<String>) -> Self {
        Self { step, text: text.into(), progress: None, detail: None }
    }
    pub fn download(step: Step, text: impl Into<String>, p: &crate::progress::Progress) -> Self {
        Self {
            step,
            text: text.into(),
            progress: if p.bytes_total > 0 { Some(p.fraction()) } else { None },
            detail: Some(crate::progress::describe(p)),
        }
    }
}

pub type OnStatus<'a> = &'a (dyn Fn(Status) + Sync);
