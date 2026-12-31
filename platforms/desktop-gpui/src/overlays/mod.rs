//! Auxiliary floating overlay window contracts (M6 target: transparent
//! always-on-top click-through `CaptionWindow` and non-activating
//! `VoiceTypingOverlay`).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    Caption,
    VoiceTyping,
}
