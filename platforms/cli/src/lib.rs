mod asr_adapter;
pub(crate) mod asr_args;
mod completion;
mod config_cmd;
mod config_template;
mod desktop_paths;
mod diagnostics;
pub mod doctor;
mod export;
mod init_config;
pub mod live_audio;
pub mod live_output;
pub mod logger;
mod models;
mod network;
mod online_asr;
pub(crate) mod runtime;
mod serve;
mod table;
mod transcribe;
pub mod transcribe_live;
pub mod update;

use clap::{Parser, Subcommand};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::future::Future;
use std::io::{self, IsTerminal, Write};
use std::pin::Pin;
use thiserror::Error;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CliOutput {
    pub stdout: String,
    pub stderr: String,
}

impl CliOutput {
    pub fn stdout(value: String) -> Self {
        Self {
            stdout: value,
            stderr: String::new(),
        }
    }

    pub fn stderr(value: String) -> Self {
        Self {
            stdout: String::new(),
            stderr: value,
        }
    }
}

pub trait CliIo: Send {
    fn stdout(&mut self) -> &mut (dyn Write + Send);
    fn stderr(&mut self) -> &mut (dyn Write + Send);
    fn stdout_is_terminal(&self) -> bool;
    fn stderr_is_terminal(&self) -> bool {
        false
    }
    fn stdin_is_terminal(&self) -> bool {
        false
    }
    fn read_line_stdin(&mut self, _buf: &mut String) -> io::Result<usize> {
        Ok(0)
    }
    fn read_to_end_stdin(&mut self, _buf: &mut Vec<u8>) -> io::Result<usize> {
        Ok(0)
    }
    fn read_bounded_stdin(&mut self, buf: &mut Vec<u8>, _limit: usize) -> io::Result<usize> {
        self.read_to_end_stdin(buf)
    }
    fn copy_bounded_stdin_to_writer(
        &mut self,
        writer: &mut (dyn Write + Send),
        limit: usize,
    ) -> io::Result<u64>;
    fn prompt_line_async<'a>(
        &'a mut self,
    ) -> Pin<Box<dyn Future<Output = io::Result<Option<String>>> + Send + 'a>> {
        Box::pin(async { Ok(None) })
    }
}

#[derive(Default)]
pub struct MemoryCliIo {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub stdin_lines: VecDeque<String>,
    pub stdin_bytes: Vec<u8>,
    pub stdout_is_terminal: bool,
    pub stdin_is_terminal: bool,
    pub stderr_is_terminal: bool,
}
impl MemoryCliIo {
    pub fn into_output(self) -> CliOutput {
        CliOutput {
            stdout: String::from_utf8_lossy(&self.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&self.stderr).into_owned(),
        }
    }
}

impl CliIo for MemoryCliIo {
    fn stdout(&mut self) -> &mut (dyn Write + Send) {
        &mut self.stdout
    }

    fn stderr(&mut self) -> &mut (dyn Write + Send) {
        &mut self.stderr
    }
    fn stdout_is_terminal(&self) -> bool {
        self.stdout_is_terminal
    }
    fn stderr_is_terminal(&self) -> bool {
        self.stderr_is_terminal
    }
    fn stdin_is_terminal(&self) -> bool {
        self.stdin_is_terminal
    }
    fn read_line_stdin(&mut self, buf: &mut String) -> io::Result<usize> {
        if let Some(line) = self.stdin_lines.pop_front() {
            buf.push_str(&line);
            Ok(line.len())
        } else {
            Ok(0)
        }
    }
    fn read_to_end_stdin(&mut self, buf: &mut Vec<u8>) -> io::Result<usize> {
        let len = self.stdin_bytes.len();
        buf.extend_from_slice(&self.stdin_bytes);
        self.stdin_bytes.clear();
        Ok(len)
    }
    fn read_bounded_stdin(&mut self, buf: &mut Vec<u8>, limit: usize) -> io::Result<usize> {
        let max_to_read = self.stdin_bytes.len().min(limit.saturating_add(1));
        buf.extend(self.stdin_bytes.drain(..max_to_read));
        Ok(max_to_read)
    }
    fn copy_bounded_stdin_to_writer(
        &mut self,
        writer: &mut (dyn Write + Send),
        limit: usize,
    ) -> io::Result<u64> {
        let max_to_read = self.stdin_bytes.len().min(limit.saturating_add(1));
        writer.write_all(&self.stdin_bytes[..max_to_read])?;
        self.stdin_bytes.drain(..max_to_read);
        Ok(max_to_read as u64)
    }
    fn prompt_line_async<'a>(
        &'a mut self,
    ) -> Pin<Box<dyn Future<Output = io::Result<Option<String>>> + Send + 'a>> {
        let line = self.stdin_lines.pop_front();
        Box::pin(async move { Ok(line) })
    }
}

struct StdinPromptRequest {
    response_tx: tokio::sync::oneshot::Sender<io::Result<Option<String>>>,
}

#[derive(Clone)]
struct StdinPromptWorkerHandle {
    request_tx: tokio::sync::mpsc::Sender<StdinPromptRequest>,
}

impl StdinPromptWorkerHandle {
    fn try_new() -> io::Result<Self> {
        let (request_tx, mut request_rx) = tokio::sync::mpsc::channel::<StdinPromptRequest>(1);
        std::thread::Builder::new()
            .name("cli-stdin-prompt-worker".into())
            .spawn(move || {
                while let Some(req) = request_rx.blocking_recv() {
                    let mut line = String::new();
                    let res = match io::stdin().read_line(&mut line) {
                        Ok(0) => Ok(None),
                        Ok(_) => Ok(Some(line)),
                        Err(e) => Err(e),
                    };
                    let _ = req.response_tx.send(res);
                }
            })?;

        Ok(Self { request_tx })
    }
}

struct StdCliIo {
    stdout: io::Stdout,
    stderr: io::Stderr,
    worker: Option<StdinPromptWorkerHandle>,
}

impl Default for StdCliIo {
    fn default() -> Self {
        Self {
            stdout: io::stdout(),
            stderr: io::stderr(),
            worker: None,
        }
    }
}

impl CliIo for StdCliIo {
    fn stdout(&mut self) -> &mut (dyn Write + Send) {
        &mut self.stdout
    }

    fn stderr(&mut self) -> &mut (dyn Write + Send) {
        &mut self.stderr
    }
    fn stdout_is_terminal(&self) -> bool {
        self.stdout.is_terminal()
    }
    fn stderr_is_terminal(&self) -> bool {
        self.stderr.is_terminal()
    }
    fn stdin_is_terminal(&self) -> bool {
        io::stdin().is_terminal()
    }
    fn read_line_stdin(&mut self, buf: &mut String) -> io::Result<usize> {
        io::stdin().read_line(buf)
    }
    fn read_to_end_stdin(&mut self, buf: &mut Vec<u8>) -> io::Result<usize> {
        use io::Read;
        io::stdin().read_to_end(buf)
    }
    fn read_bounded_stdin(&mut self, buf: &mut Vec<u8>, limit: usize) -> io::Result<usize> {
        use io::Read;
        io::stdin()
            .take(limit.saturating_add(1) as u64)
            .read_to_end(buf)
    }
    fn copy_bounded_stdin_to_writer(
        &mut self,
        writer: &mut (dyn Write + Send),
        limit: usize,
    ) -> io::Result<u64> {
        use io::Read;
        io::copy(
            &mut io::stdin().take(limit.saturating_add(1) as u64),
            writer,
        )
    }
    fn prompt_line_async<'a>(
        &'a mut self,
    ) -> Pin<Box<dyn Future<Output = io::Result<Option<String>>> + Send + 'a>> {
        let worker_res = match &self.worker {
            Some(w) => Ok(w.clone()),
            None => match StdinPromptWorkerHandle::try_new() {
                Ok(w) => {
                    self.worker = Some(w.clone());
                    Ok(w)
                }
                Err(err) => Err(err),
            },
        };
        Box::pin(async move {
            let worker = worker_res?;
            let (response_tx, response_rx) = tokio::sync::oneshot::channel();
            if worker
                .request_tx
                .send(StdinPromptRequest { response_tx })
                .await
                .is_err()
            {
                return Ok(None);
            }
            match response_rx.await {
                Ok(res) => res,
                Err(_) => Ok(None),
            }
        })
    }
}

#[derive(Debug, Error)]
pub enum CliError {
    #[error("{0}")]
    Usage(String),
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    Serialize(String),
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Network(String),
    #[error("{0}")]
    Model(String),
    #[error("{0}")]
    Other(String),
    #[error("Cancelled: {0}")]
    Cancelled(String),
}

impl CliError {
    pub fn exit_code(&self) -> u8 {
        match self {
            CliError::Usage(_) => 2,
            CliError::Validation(_) => 2,
            CliError::Serialize(_) => 1,
            CliError::Io(_) => 5,
            CliError::Network(_) => 4,
            CliError::Model(_) => 3,
            CliError::Other(_) => 1,
            CliError::Cancelled(_) => 130,
        }
    }
}

pub type CliResult<T> = Result<T, CliError>;

pub(crate) fn map_runtime_fs_error(error: sona_runtime_fs::RuntimeFsError) -> CliError {
    let message = error.to_string();
    match error {
        sona_runtime_fs::RuntimeFsError::FileSystem(_)
        | sona_runtime_fs::RuntimeFsError::AlreadyExists { .. } => CliError::Io(message),
        sona_runtime_fs::RuntimeFsError::Serialization { .. } => CliError::Serialize(message),
        sona_runtime_fs::RuntimeFsError::Config(_)
        | sona_runtime_fs::RuntimeFsError::Validation(_) => CliError::Validation(message),
    }
}

const CLI_HELP_TEMPLATE: &str = "\
{about-with-newline}
{usage-heading} {usage}

Transcription:
  transcribe  Transcribe audio with local or online ASR; local ASR also accepts video
  live        Transcribe live audio using local or online ASR [alias: transcribe-live]

Resources & Devices:
  models      Manage, download, verify, and inspect preset ASR models
  providers   Lists supported online ASR providers
  devices     Lists available audio input (microphone) devices

Conversion & Formatting:
  export      Exports transcript JSON segments into subtitle or text files (srt, vtt, txt, md, json) [alias: convert]

Configuration & Service:
  config      Inspects and manages Sona CLI configuration
  serve       Runs the shared local HTTP API server

System & Diagnostics:
  doctor      Checks system dependencies, audio devices, and models directory
  update      Check for updates and download Sona Desktop installation packages
  completion  Generates or installs shell auto-completion scripts

Options:
{options}{after-help}";

/// Standalone Sona command line interface.
#[derive(Debug, Parser)]
#[command(
    name = "sona-cli",
    version = env!("SONA_DISPLAY_VERSION"),
    about = "Standalone CLI backed by sona-core",
    help_template = CLI_HELP_TEMPLATE,
    after_help = "Quick Start:\n  1. Inspect & download a local ASR model:\n       sona-cli models list\n       sona-cli models download whisper-turbo\n  2. Transcribe an audio or video file:\n       sona-cli transcribe ./sample.wav -m whisper-turbo\n       sona-cli transcribe ./sample.wav -m whisper-turbo -o ./transcript.srt\n  3. Transcribe via cloud provider:\n       export GROQ_API_KEY=\"...\"\n       sona-cli transcribe ./sample.wav --online-provider groq-whisper\n  4. Live streaming transcription:\n       sona-cli live -m sensevoice\n       ffmpeg -i audio.wav -f s16le -ac 1 -ar 16000 - | \\\n         sona-cli live --input stdin -m sensevoice\n  5. Install shell completion:\n       sona-cli completion powershell --install\n       sona-cli completion zsh --install\n\nUse 'sona-cli <COMMAND> --help' for command-specific options."
)]
struct Cli {
    /// Enable verbose logging (-v for info, -vv for debug).
    #[arg(short = 'v', long, action = clap::ArgAction::Count, global = true)]
    verbose: u8,

    /// Network proxy: env (default), system, direct, or a proxy URL (http://, https://, socks5://, socks5h://).
    #[arg(
        long,
        value_name = "PROXY",
        global = true,
        help = "Network proxy: env (default), system, direct, or a proxy URL (http://..., https://..., socks5://...)"
    )]
    proxy: Option<String>,

    #[command(subcommand)]
    command: Commands,
}

/// Returns the clap Command definition for sona-cli, suitable for doc generation, reflection, and completion.
pub fn cli_command() -> clap::Command {
    <Cli as clap::CommandFactory>::command()
}
#[derive(Debug, Subcommand)]
enum Commands {
    /// Builds diagnostics snapshots from host-provided facts.
    #[command(hide = true)]
    Diagnostics(diagnostics::DiagnosticsArgs),
    /// Exports transcript JSON segments into subtitle or text files (srt, vtt, txt, md, json).
    #[command(name = "export", visible_alias = "convert")]
    Export(export::ExportArgs),
    /// Resolves a filesystem path using the shared runtime status contract.
    #[command(hide = true)]
    PathStatus {
        /// Filesystem path to inspect.
        #[arg(value_name = "PATH", help = "Filesystem path to inspect")]
        path: String,
    },
    /// Inspects and manages Sona CLI configuration.
    Config(config_cmd::ConfigArgs),
    /// Manage, download, verify, and inspect preset ASR models.
    Models(models::ModelsArgs),
    /// Runs the shared local HTTP API server.
    Serve(serve::ServeArgs),
    /// Transcribe audio with local or online ASR; local ASR also accepts video.
    Transcribe(transcribe::TranscribeArgs),
    /// Transcribe live audio using local or online ASR.
    #[command(name = "live", visible_alias = "transcribe-live")]
    Live(transcribe_live::TranscribeLiveArgs),
    /// Generates or installs shell auto-completion scripts.
    Completion(CompletionArgs),
    /// Checks system dependencies, audio devices, and models directory.
    Doctor(doctor::DoctorArgs),
    /// Lists available audio input (microphone) devices.
    Devices(DevicesArgs),
    /// Lists supported online ASR providers.
    Providers(ProvidersArgs),
    /// Check for updates and download Sona Desktop installation packages (CLI self-update is not packaged; update CLI via cargo or package manager).
    Update(update::UpdateArgs),
}

#[derive(Debug, clap::Args)]
#[command(
    about = "Lists available audio input (microphone) devices",
    after_help = "Examples:\n  sona-cli devices\n  sona-cli devices --json"
)]
pub struct DevicesArgs {
    /// Print machine-readable JSON.
    #[arg(short = 'j', long, help = "Print machine-readable JSON")]
    pub json: bool,
}

#[derive(Debug, clap::Args)]
#[command(
    about = "Lists supported online ASR providers and their models",
    after_help = "Examples:\n  sona-cli providers\n  sona-cli providers --models\n  sona-cli providers groq-whisper\n  sona-cli providers --json"
)]
pub struct ProvidersArgs {
    /// Optional provider ID to inspect in detail (e.g. groq-whisper, volcengine-doubao).
    #[arg(
        value_name = "PROVIDER",
        help = "Optional provider ID to inspect in detail"
    )]
    pub provider: Option<String>,
    /// Display supported models and recommendations for all providers.
    #[arg(short = 'm', long, help = "Show supported models for each provider")]
    pub models: bool,
    /// Print machine-readable JSON.
    #[arg(short = 'j', long, help = "Print machine-readable JSON")]
    pub json: bool,
}
#[derive(Debug, clap::Args)]
#[command(
    about = "Generates or installs shell auto-completion scripts",
    after_help = "Examples:\n  sona-cli completion powershell --install\n  sona-cli completion zsh --install\n  sona-cli completion bash --install\n  sona-cli completion fish --install\n  sona-cli completion powershell --uninstall\n  sona-cli completion bash > ~/.local/share/bash-completion/completions/sona-cli"
)]
pub struct CompletionArgs {
    /// Target shell to generate completions for: bash, elvish, fish, powershell, zsh.
    #[arg(value_enum)]
    pub shell: clap_complete::Shell,
    /// Install completion script to a standalone file and register a minimal profile loader.
    #[arg(long, conflicts_with = "uninstall")]
    pub install: bool,
    /// Remove the installed standalone completion script and profile loader block.
    #[arg(long, conflicts_with = "install")]
    pub uninstall: bool,
}
enum ParsedCli {
    Command(Box<Cli>),
    EarlyExit(CliOutput),
}

fn parse_cli_args<I, T>(args: I) -> CliResult<ParsedCli>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    match Cli::try_parse_from(args) {
        Ok(cli) => Ok(ParsedCli::Command(Box::new(cli))),
        Err(error) => match error.kind() {
            clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion => {
                Ok(ParsedCli::EarlyExit(CliOutput::stdout(error.to_string())))
            }
            _ => Err(CliError::Usage(error.to_string())),
        },
    }
}

pub async fn run_cli_from_args_async<I, T>(args: I) -> CliResult<CliOutput>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let (command, verbose, proxy) = match parse_cli_args(args)? {
        ParsedCli::Command(cli) => (cli.command, cli.verbose, cli.proxy),
        ParsedCli::EarlyExit(output) => return Ok(output),
    };
    let mut io = MemoryCliIo::default();
    match dispatch(command, verbose, proxy, &mut io).await? {
        Some(output) => Ok(output),
        None => Ok(io.into_output()),
    }
}

fn run_command_with_memory_io(
    command: Commands,
    verbose: u8,
    proxy: Option<String>,
    mut io: MemoryCliIo,
) -> CliResult<CliOutput> {
    init_command_logger(&command, verbose);
    init_cli_proxy_baseline(proxy.as_deref())?;
    match try_dispatch_sync(command, &mut io) {
        DispatchTarget::Handled(res) => match res? {
            Some(output) => Ok(output),
            None => Ok(io.into_output()),
        },
        DispatchTarget::RequiresAsync(cmd) => runtime::block_on(async move {
            match dispatch_async(*cmd, proxy, &mut io).await? {
                Some(output) => Ok(output),
                None => Ok(io.into_output()),
            }
        })?,
    }
}

pub fn run_cli_from_args<I, T>(args: I) -> CliResult<CliOutput>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let (command, verbose, proxy) = match parse_cli_args(args)? {
        ParsedCli::Command(cli) => (cli.command, cli.verbose, cli.proxy),
        ParsedCli::EarlyExit(output) => return Ok(output),
    };
    run_command_with_memory_io(command, verbose, proxy, MemoryCliIo::default())
}

pub fn run_cli_from_args_with_stdin<I, T>(args: I, stdin_bytes: Vec<u8>) -> CliResult<CliOutput>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let (command, verbose, proxy) = match parse_cli_args(args)? {
        ParsedCli::Command(cli) => (cli.command, cli.verbose, cli.proxy),
        ParsedCli::EarlyExit(output) => return Ok(output),
    };
    run_command_with_memory_io(
        command,
        verbose,
        proxy,
        MemoryCliIo {
            stdin_bytes,
            ..Default::default()
        },
    )
}

pub fn run_cli_from_args_with_terminal_stdin<I, T>(args: I) -> CliResult<CliOutput>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let (command, verbose, proxy) = match parse_cli_args(args)? {
        ParsedCli::Command(cli) => (cli.command, cli.verbose, cli.proxy),
        ParsedCli::EarlyExit(output) => return Ok(output),
    };
    run_command_with_memory_io(
        command,
        verbose,
        proxy,
        MemoryCliIo {
            stdin_is_terminal: true,
            ..Default::default()
        },
    )
}

pub fn run_cli_from_args_with_terminal_stdout<I, T>(args: I) -> CliResult<CliOutput>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let (command, verbose, proxy) = match parse_cli_args(args)? {
        ParsedCli::Command(cli) => (cli.command, cli.verbose, cli.proxy),
        ParsedCli::EarlyExit(output) => return Ok(output),
    };
    run_command_with_memory_io(
        command,
        verbose,
        proxy,
        MemoryCliIo {
            stdout_is_terminal: true,
            ..Default::default()
        },
    )
}

pub async fn run_cli_with_io_async<I, T>(
    args: I,
    io: &mut (dyn CliIo + Send),
) -> CliResult<Option<CliOutput>>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let (command, verbose, proxy) = match parse_cli_args(args)? {
        ParsedCli::Command(cli) => (cli.command, cli.verbose, cli.proxy),
        ParsedCli::EarlyExit(output) => return Ok(Some(output)),
    };
    dispatch(command, verbose, proxy, io).await
}

fn write_cli_output(io: &mut (dyn CliIo + Send), output: Option<CliOutput>) -> CliResult<()> {
    if let Some(output) = output {
        if !output.stdout.is_empty() {
            writeln!(io.stdout(), "{}", output.stdout)
                .map_err(|error| CliError::Io(format!("Failed to write stdout: {error}")))?;
        }
        if !output.stderr.is_empty() {
            writeln!(io.stderr(), "{}", output.stderr)
                .map_err(|error| CliError::Io(format!("Failed to write stderr: {error}")))?;
        }
    }
    Ok(())
}

pub fn execute_cli_from_args<I, T>(args: I) -> CliResult<()>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let mut io = StdCliIo::default();
    let (command, verbose, proxy) = match parse_cli_args(args)? {
        ParsedCli::Command(cli) => (cli.command, cli.verbose, cli.proxy),
        ParsedCli::EarlyExit(output) => {
            if !output.stdout.is_empty() {
                write!(io.stdout(), "{}", output.stdout)
                    .map_err(|error| CliError::Io(format!("Failed to write stdout: {error}")))?;
            }
            return Ok(());
        }
    };
    init_command_logger(&command, verbose);
    init_cli_proxy_baseline(proxy.as_deref())?;
    match try_dispatch_sync(command, &mut io) {
        DispatchTarget::Handled(res) => write_cli_output(&mut io, res?),
        DispatchTarget::RequiresAsync(cmd) => runtime::block_on(async move {
            let res = dispatch_async(*cmd, proxy, &mut io).await?;
            write_cli_output(&mut io, res)
        })?,
    }
}

pub async fn execute_cli_from_args_async<I, T>(args: I) -> CliResult<()>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let mut io = StdCliIo::default();
    let (command, verbose, proxy) = match parse_cli_args(args)? {
        ParsedCli::Command(cli) => (cli.command, cli.verbose, cli.proxy),
        ParsedCli::EarlyExit(output) => {
            if !output.stdout.is_empty() {
                write!(io.stdout(), "{}", output.stdout)
                    .map_err(|error| CliError::Io(format!("Failed to write stdout: {error}")))?;
            }
            return Ok(());
        }
    };
    init_command_logger(&command, verbose);
    init_cli_proxy_baseline(proxy.as_deref())?;
    let maybe_output = match try_dispatch_sync(command, &mut io) {
        DispatchTarget::Handled(res) => res?,
        DispatchTarget::RequiresAsync(cmd) => dispatch_async(*cmd, proxy, &mut io).await?,
    };
    write_cli_output(&mut io, maybe_output)
}

enum DispatchTarget {
    Handled(CliResult<Option<CliOutput>>),
    RequiresAsync(Box<Commands>),
}

fn init_command_logger(command: &Commands, verbose: u8) {
    let default_level = match verbose {
        0 => match command {
            Commands::Serve(_) => log::LevelFilter::Info,
            _ => log::LevelFilter::Warn,
        },
        1 => log::LevelFilter::Info,
        _ => log::LevelFilter::Debug,
    };
    logger::init_logger(default_level);
}

fn try_dispatch_sync(command: Commands, io: &mut (dyn CliIo + Send)) -> DispatchTarget {
    match command {
        Commands::Diagnostics(args) => {
            DispatchTarget::Handled(diagnostics::run_diagnostics(args).map(Some))
        }
        Commands::Export(args) => DispatchTarget::Handled(export::run_export(args, io).map(Some)),
        Commands::PathStatus { path } => DispatchTarget::Handled(
            render_path_status_json(&path)
                .map(CliOutput::stdout)
                .map(Some),
        ),
        Commands::Config(args) => DispatchTarget::Handled(config_cmd::run_config(args).map(Some)),
        Commands::Completion(args) => {
            let mut cmd = <Cli as clap::CommandFactory>::command();
            let res = if args.install {
                completion::install_completion(args.shell, &mut cmd, env!("SONA_DISPLAY_VERSION"))
                    .map(Some)
            } else if args.uninstall {
                completion::uninstall_completion(args.shell).map(Some)
            } else {
                completion::generate_raw_script(args.shell, &mut cmd)
                    .map(|script| Some(CliOutput::stdout(script)))
            };
            DispatchTarget::Handled(res)
        }
        Commands::Devices(args) => DispatchTarget::Handled(run_devices(args).map(Some)),
        Commands::Providers(args) => DispatchTarget::Handled(run_providers(args).map(Some)),
        Commands::Models(args) if models::is_sync_models_command(&args) => {
            DispatchTarget::Handled(models::run_sync_models(args, io).map(Some))
        }
        async_cmd => DispatchTarget::RequiresAsync(Box::new(async_cmd)),
    }
}

fn init_cli_proxy_baseline(cli_proxy: Option<&str>) -> CliResult<()> {
    let config = if let Some(raw) = cli_proxy.map(str::trim).filter(|s| !s.is_empty()) {
        network::parse_proxy_setting(raw)?
    } else {
        sona_core::network::NetworkProxyConfig {
            mode: sona_core::network::NetworkProxyMode::Env,
            ..Default::default()
        }
    };
    sona_core::network::set_global_network_proxy_config(config);
    Ok(())
}

async fn dispatch_async(
    command: Commands,
    proxy: Option<String>,
    io: &mut (dyn CliIo + Send),
) -> CliResult<Option<CliOutput>> {
    let output = match command {
        Commands::Models(args) => models::run_models(args, proxy, io).await?,
        Commands::Serve(args) => serve::run_serve(args, proxy, io).await?,
        Commands::Transcribe(args) => transcribe::run_transcribe(args, proxy, io).await?,
        Commands::Live(args) => {
            transcribe_live::run_transcribe_live(args, proxy, io).await?;
            return Ok(None);
        }
        Commands::Doctor(args) => doctor::run_doctor(args, io).await?,
        Commands::Update(args) => update::run_update(args, proxy, io).await?,
        other => match try_dispatch_sync(other, io) {
            DispatchTarget::Handled(res) => return res,
            DispatchTarget::RequiresAsync(_) => unreachable!(),
        },
    };
    Ok(Some(output))
}

async fn dispatch(
    command: Commands,
    verbose: u8,
    proxy: Option<String>,
    io: &mut (dyn CliIo + Send),
) -> CliResult<Option<CliOutput>> {
    init_command_logger(&command, verbose);
    init_cli_proxy_baseline(proxy.as_deref())?;
    match try_dispatch_sync(command, io) {
        DispatchTarget::Handled(res) => res,
        DispatchTarget::RequiresAsync(cmd) => dispatch_async(*cmd, proxy, io).await,
    }
}

fn run_devices(args: DevicesArgs) -> CliResult<CliOutput> {
    let devices = live_audio::microphone_device_names().map_err(CliError::Io)?;
    let default_device = live_audio::default_microphone_device_name();
    if args.json {
        let json_val = serde_json::json!({
            "default_device": default_device,
            "devices": devices.iter().enumerate().map(|(idx, d)| {
                serde_json::json!({
                    "index": idx,
                    "name": d,
                    "is_default": default_device.as_deref() == Some(d.as_str()),
                })
            }).collect::<Vec<_>>()
        });
        let output = serde_json::to_string_pretty(&json_val)
            .map_err(|e| CliError::Serialize(e.to_string()))?;
        Ok(CliOutput::stdout(output))
    } else {
        let output = transcribe_live::format_input_device_list(&devices, default_device.as_deref());
        Ok(CliOutput::stdout(output))
    }
}

fn run_providers(args: ProvidersArgs) -> CliResult<CliOutput> {
    if args.json {
        if let Some(provider_id) = &args.provider {
            let p = sona_core::ports::asr::find_online_asr_provider(provider_id).ok_or_else(|| {
                CliError::Validation(format!(
                    "Unknown online ASR provider '{provider_id}'. Run 'sona-cli providers' to see available providers."
                ))
            })?;
            let mut modes = vec!["batch"];
            if p.streaming.supported.unwrap_or(false) {
                modes.push("streaming");
            }
            let configured = p
                .default_api_key_env()
                .is_some_and(|var| std::env::var_os(var).is_some_and(|val| !val.is_empty()));
            let json_val = serde_json::json!({
                "id": p.id,
                "default_env_var": p.default_api_key_env(),
                "configured": configured,
                "modes": modes,
                "spec": p.spec,
                "models": p.models,
            });
            let output = serde_json::to_string_pretty(&json_val)
                .map_err(|e| CliError::Serialize(e.to_string()))?;
            return Ok(CliOutput::stdout(output));
        }
        let providers = sona_core::ports::asr::online_asr_providers();
        let json_arr = providers
            .iter()
            .map(|p| {
                let mut modes = vec!["batch"];
                if p.streaming.supported.unwrap_or(false) {
                    modes.push("streaming");
                }
                let configured = p
                    .default_api_key_env()
                    .is_some_and(|var| std::env::var_os(var).is_some_and(|val| !val.is_empty()));
                serde_json::json!({
                    "id": p.id,
                    "default_env_var": p.default_api_key_env(),
                    "configured": configured,
                    "modes": modes,
                    "models": p.models,
                })
            })
            .collect::<Vec<_>>();
        let output = serde_json::to_string_pretty(&json_arr)
            .map_err(|e| CliError::Serialize(e.to_string()))?;
        Ok(CliOutput::stdout(output))
    } else if let Some(provider_id) = &args.provider {
        let output = online_asr::render_online_provider_detail(provider_id)?;
        Ok(CliOutput::stdout(output))
    } else if args.models {
        Ok(CliOutput::stdout(
            online_asr::render_online_providers_with_models(),
        ))
    } else {
        Ok(CliOutput::stdout(
            online_asr::render_online_providers_table(),
        ))
    }
}

pub fn render_path_status_json(path: &str) -> CliResult<String> {
    let status = sona_runtime_fs::resolve_runtime_path_status(path);
    serde_json::to_string_pretty(&status).map_err(|error| CliError::Serialize(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serve_invalid_ip_whitelist_is_validation_error() {
        let error = run_cli_from_args(["sona-cli", "serve", "--ip-whitelist", "not-a-rule"])
            .expect_err("invalid whitelist should fail before server startup");

        assert!(matches!(error, CliError::Validation(_)));
        assert_eq!(error.exit_code(), 2);
        assert_eq!(error.to_string(), "Invalid IP rule format: not-a-rule");
    }

    #[test]
    fn structured_error_categories_keep_exit_code_contracts() {
        assert_eq!(
            CliError::Validation("invalid input".to_string()).exit_code(),
            2
        );
        assert_eq!(
            CliError::Serialize("failed to render output".to_string()).exit_code(),
            1
        );
        assert_eq!(
            CliError::Io("storage unavailable".to_string()).exit_code(),
            5
        );
    }

    #[test]
    fn runtime_filesystem_errors_map_to_existing_cli_categories() {
        let filesystem = map_runtime_fs_error(sona_runtime_fs::RuntimeFsError::FileSystem(
            sona_core::ports::fs::FileSystemError::new(
                sona_core::ports::fs::FileSystemOperation::ReadText,
                "missing.toml",
                "not found",
            ),
        ));
        let serialization = map_runtime_fs_error(sona_runtime_fs::RuntimeFsError::Serialization {
            path: "settings.json".into(),
            reason: "invalid JSON".into(),
        });
        let validation = map_runtime_fs_error(sona_runtime_fs::RuntimeFsError::Validation(
            sona_core::runtime::error::RuntimeValidationError::new("input", "invalid input"),
        ));
        let already_exists = map_runtime_fs_error(sona_runtime_fs::RuntimeFsError::AlreadyExists {
            context: "Output file",
            path: "output.txt".into(),
            hint: "Use --force to overwrite.",
        });
        assert!(matches!(filesystem, CliError::Io(_)));
        assert_eq!(filesystem.exit_code(), 5);
        assert!(matches!(already_exists, CliError::Io(_)));
        assert_eq!(already_exists.exit_code(), 5);
        assert!(matches!(serialization, CliError::Serialize(_)));
        assert_eq!(serialization.exit_code(), 1);
        assert!(matches!(validation, CliError::Validation(_)));
        assert_eq!(validation.exit_code(), 2);
    }

    #[test]
    fn std_cli_io_prompt_worker_reuses_single_thread() {
        let mut io = StdCliIo::default();
        assert!(io.worker.is_none());
        let fut1 = io.prompt_line_async();
        drop(fut1);
        assert!(io.worker.is_some());
        let worker_tx = io.worker.as_ref().unwrap().request_tx.clone();

        let fut2 = io.prompt_line_async();
        drop(fut2);
        assert!(io.worker.is_some());
        assert!(
            io.worker
                .as_ref()
                .unwrap()
                .request_tx
                .same_channel(&worker_tx)
        );
    }

    #[test]
    fn test_execute_cli_from_args_early_exit_version() {
        let result = execute_cli_from_args(["sona-cli", "-V"]);
        assert!(result.is_ok());
    }

    #[test]
    fn test_execute_cli_from_args_early_exit_help() {
        let result = execute_cli_from_args(["sona-cli", "--help"]);
        assert!(result.is_ok());
    }

    #[test]
    fn test_execute_cli_from_args_sync_commands() {
        let result = execute_cli_from_args(["sona-cli", "completion", "bash"]);
        assert!(result.is_ok());

        let result = execute_cli_from_args(["sona-cli", "providers"]);
        assert!(result.is_ok());

        let result = execute_cli_from_args(["sona-cli", "devices"]);
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_execute_cli_from_args_async_early_exit_version() {
        let result = execute_cli_from_args_async(["sona-cli", "-V"]).await;
        assert!(result.is_ok());
    }

    #[test]
    fn global_proxy_flag_parses_before_and_after_network_subcommands() {
        for argv in [
            ["sona-cli", "--proxy", "direct", "transcribe", "a.wav"].as_slice(),
            ["sona-cli", "transcribe", "a.wav", "--proxy", "direct"].as_slice(),
            ["sona-cli", "--proxy", "env", "live"].as_slice(),
            ["sona-cli", "live", "--proxy", "system"].as_slice(),
            ["sona-cli", "--proxy", "socks5://127.0.0.1:1080", "serve"].as_slice(),
            ["sona-cli", "serve", "--proxy", "http://127.0.0.1:7890"].as_slice(),
            [
                "sona-cli",
                "--proxy",
                "direct",
                "models",
                "download",
                "silero-vad",
            ]
            .as_slice(),
            ["sona-cli", "update", "--check", "--proxy", "direct"].as_slice(),
        ] {
            let parsed = Cli::try_parse_from(argv).expect("global --proxy should parse");
            assert!(parsed.proxy.is_some());
        }
    }

    #[test]
    fn invalid_global_proxy_fails_with_validation_error() {
        let err = run_cli_from_args(["sona-cli", "--proxy", "ftp://127.0.0.1:21", "providers"])
            .expect_err("unsupported proxy scheme should fail");
        assert!(matches!(err, CliError::Validation(_)));
        assert_eq!(err.exit_code(), 2);
    }
}
