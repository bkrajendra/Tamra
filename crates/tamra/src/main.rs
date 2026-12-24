// SPDX-License-Identifier: GPL-3.0-or-later
//! `tamra`: opens a KiCad project in the browser. It reads the project and never writes to it.

mod bridge;
mod checks;
mod live;
mod render;
mod scene;
mod server;
mod watch;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Args, Parser, Subcommand};
use tamra_kicad::Project;
use tokio::net::TcpListener;
use tokio::task::JoinSet;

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
    /// A project folder, or a .kicad_pro, .kicad_sch, or .kicad_pcb file
    path: PathBuf,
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
    let project = Project::locate(&options.path)?;
    let first = project.clone();
    let loaded = tokio::task::spawn_blocking(move || first.load(&Default::default())).await??;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, options.port)).await?;
    let port = listener.local_addr()?.port();
    let token = server::new_token()?;
    let url = format!("http://127.0.0.1:{port}/?token={token}");

    let bridge = bridge::Bridge::new()?;
    // Looks at the files before they are drawn, so that no change falls in between.
    let watcher = watch::Watcher::new(&project.dir);
    let state = Arc::new(render::State::new(project.clone(), &loaded));
    drop(loaded);
    let mut tasks = JoinSet::new();
    tasks.spawn(render::keep_drawn(
        state.clone(),
        options.kicad_cli.into_iter().collect(),
    ));
    tasks.spawn(render::watch_publishers(state.clone()));
    tasks.spawn(render::keep_checked(state.clone()));
    tasks.spawn(render::keep_scene(state.clone()));
    let watched = state.clone();
    tasks.spawn(watcher.run(move || watched.files_changed()));

    eprintln!("Tamra is at {url}\nPress Ctrl+C to stop.");
    if browser {
        if let Err(error) = opener::open_browser(&url) {
            eprintln!("tamra: could not start a browser ({error}); open the address above");
        }
    }
    // The port accepts connections from here on. Without a registration only live changes are missed.
    let registering = bridge.clone();
    let _registered = tokio::task::spawn_blocking(move || {
        let dir = bridge::registration_dir()?;
        registering
            .register(&dir, port, &project)
            .inspect_err(|error| tracing::warn!(dir = %dir.display(), %error, "live changes are off"))
            .ok()
    })
    .await?;

    // Waits for the signal beside the server and not inside it: an open connection must not delay
    // the exit, and leaving this function removes the snapshot.
    let app = server::router(state, port, token, bridge);
    tokio::select! {
        result = async { axum::serve(listener, app).await } => result?,
        _ = stop_signal() => {}
    }
    tasks.shutdown().await;
    Ok(())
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
