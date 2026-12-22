use std::process::ExitCode;

fn main() -> ExitCode {
    if let Some(exit_code) = sona_llama_cpp::maybe_run_vulkan_probe_child() {
        return exit_code;
    }
    sona_llama_cpp::enable_subprocess_vulkan_probe();

    sona_cli::logger::setup_cli_panic_hook();
    match sona_cli::execute_cli_from_args(std::env::args_os()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(error.exit_code())
        }
    }
}
