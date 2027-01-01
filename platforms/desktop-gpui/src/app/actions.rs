use gpui_kit::{App, KeyBinding, actions};

actions!(
    sona,
    [
        Quit,
        OpenSettings,
        SwitchModeCreate,
        SwitchModeProjects,
        SwitchModeTools,
        ToggleTheme,
        ToggleCaption,
        CheckForUpdates,
        FindInTranscript,
        ReplaceInTranscript,
    ]
);

pub fn bind_global_keys(cx: &mut App) {
    cx.bind_keys([
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-q", Quit, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-q", Quit, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-,", OpenSettings, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-,", OpenSettings, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-1", SwitchModeCreate, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-1", SwitchModeCreate, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-2", SwitchModeProjects, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-2", SwitchModeProjects, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-3", SwitchModeTools, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-3", SwitchModeTools, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-f", FindInTranscript, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-f", FindInTranscript, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-h", ReplaceInTranscript, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-h", ReplaceInTranscript, None),
    ]);
}
