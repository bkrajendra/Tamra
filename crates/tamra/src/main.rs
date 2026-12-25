// SPDX-License-Identifier: GPL-3.0-or-later
//! `tamra`: opens a KiCad project in the browser. It reads the project and never writes to it.

mod bridge;
mod checks;
mod folders;
mod host;
mod live;
mod recent;
mod render;
mod scene;
mod server;
mod tools;
mod watch;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Args, Parser, Subcommand};
use tokio::net::TcpListener;

#[derive(Parser)]
#[command(version, about = "Local viewer for KiCad projects")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show a project in the default browser
    Open(Options),
    /// Show a project and print its address, without starting a browser
    Serve(Options),
}

#[derive(Args)]
struct Options {
    /// A project folder, or a .kicad_pro, .kicad_sch, or .kicad_pcb file. Without it, choose one in the browser
    path: Option<PathBuf>,
    /// The port on 127.0.0.1 (0 takes a free one)
    #[arg(long, default_value_t = 0)]
    port: u16,
    /// The kicad-cli to use instead of searching for one
    #[arg(long)]
    kicad_cli: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("TAMRA_LOG").unwrap_or_else(|_| "tamra=info,warn".into()),
        )
        .init();
    let (options, browser) = match Cli::parse().command {
        Command::Open(options) => (options, true),
        Command::Serve(options) => (options, false),
    };
    match run(options, browser).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tamra: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(options: Options, browser: bool) -> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, options.port)).await?;
    let port = listener.local_addr()?.port();
    let token = server::new_token()?;
    let url = format!("http://127.0.0.1:{port}/?token={token}");

    let host = Arc::new(host::Host::new(
        port,
        tools::Tools::new(options.kicad_cli.into_iter().collect()),
        recent::Recent::of_user(),
    ));
    let looking = host.clone();
    tokio::spawn(async move { looking.tools().check().await });
    if let Some(path) = &options.path {
        host.open(path).await?;
    }

    eprintln!("Tamra is at {url}\nPress Ctrl+C to stop.");
    if browser {
        if let Err(error) = opener::open_browser(&url) {
            eprintln!("tamra: could not start a browser ({error}); open the address above");
        }
    }

    // Waits for the signal beside the server and not inside it: an open connection must not delay
    // the exit, and leaving this function removes the snapshot.
    let app = server::router(host.clone(), port, token);
    let result = tokio::select! {
        result = async { axum::serve(listener, app).await } => result,
        _ = stop_signal() => Ok(()),
    };
    host.close().await;
    Ok(result?)
}

async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
