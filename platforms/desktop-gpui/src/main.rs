// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    if let Some(exit_code) = sona_llama_cpp::maybe_run_vulkan_probe_child() {
        return exit_code;
    }
    sona_llama_cpp::enable_subprocess_vulkan_probe();

    sona_desktop_gpui::run();
    ExitCode::SUCCESS
}
