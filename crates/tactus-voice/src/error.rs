use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum VoiceError {
    #[error("could not load {}", .0.display())]
    Runtime(PathBuf),
    #[error("libvosk.dll has no {0}")]
    Symbol(&'static str),
    #[error("the speech model could not be loaded")]
    Model,
    #[error("the recognizer could not be created")]
    Recognizer,
    #[error("text passed to Vosk contains a NUL character")]
    Nul,
    #[error("no microphone was found")]
    NoMicrophone,
    #[error("unsupported microphone format {0}")]
    Format(String),
    #[error("microphone: {0}")]
    Microphone(String),
}

impl From<std::ffi::NulError> for VoiceError {
    fn from(_: std::ffi::NulError) -> Self {
        Self::Nul
    }
}

pub(crate) fn microphone(error: impl std::fmt::Display) -> VoiceError {
    VoiceError::Microphone(error.to_string())
}
