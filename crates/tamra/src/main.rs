// SPDX-License-Identifier: GPL-3.0-or-later
//! `tamra`: opens a KiCad project in the browser. It reads the project and never writes to it.

mod app;
mod bridge;
mod checks;
mod folders;
mod host;
mod install;
mod json;
mod live;
mod recent;
mod render;
mod scene;
mod server;
mod settings;
mod tools;
mod watch;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Args, Parser, Subcommand};
use tokio::net::TcpListener;

use app::{Address, Place};

#[derive(Parser)]
#[command(version, about = "Local viewer for KiCad projects")]
struct Cli {
    /// Without one, Tamra runs in the background and shows its start page
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Show a project in the default browser
    Open(Options),
    /// Show a project and print its address, without starting a browser
    Serve(Options),
    /// What Tamra starts itself with, to run without a terminal
    #[command(hide = true)]
    Background,
}

#[derive(Args, Default)]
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

/// Who started Tamra, and so how it is shown and when it ends.
enum Way {
    Terminal { browser: bool },
    Background(Place),
}

fn main() -> ExitCode {
    let done = match Cli::parse().command {
        None => app::show().map_err(Into::into),
        Some(Command::Open(options)) => run(options, Way::Terminal { browser: true }),
        Some(Command::Serve(options)) => run(options, Way::Terminal { browser: false }),
        Some(Command::Background) => match Place::take() {
            Ok(Some(place)) => run(Options::default(), Way::Background(place)),
            // Another one was faster, and will be shown.
            Ok(None) => Ok(()),
            Err(error) => Err(error.into()),
        },
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tamra: {error}");
            ExitCode::FAILURE
        }
    }
}

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn run(options: Options, way: Way) -> Outcome {
    let log = tracing_subscriber::fmt().with_env_filter(
        tracing_subscriber::EnvFilter::try_from_env("TAMRA_LOG").unwrap_or_else(|_| "tamra=info,warn".into()),
    );
    match &way {
        Way::Terminal { .. } => log.with_writer(std::io::stderr).init(),
        Way::Background(place) => log.with_ansi(false).with_writer(place.log()?).init(),
    }
    let result = tokio::runtime::Runtime::new()?.block_on(serve(options, &way));
    if let (Err(error), Way::Background(_)) = (&result, &way) {
        tracing::error!("{error}");
    }
    result
}

async fn serve(options: Options, way: &Way) -> Outcome {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, options.port)).await?;
    let address = Address {
        port: listener.local_addr()?.port(),
        token: server::new_token()?,
    };

    let host = Arc::new(host::Host::new(
        address.port,
        tools::Tools::new(options.kicad_cli.into_iter().collect()),
        recent::Recent::of_user(),
        settings::Kept::of_user(),
    ));
    let looking = host.clone();
    tokio::spawn(async move { looking.tools().check().await });
    if let Some(path) = &options.path {
        host.open(path).await?;
    }

    match way {
        Way::Terminal { browser } => {
            let url = address.url();
            eprintln!("Tamra is at {url}\nPress Ctrl+C to stop.");
            if *browser {
                if let Err(error) = opener::open_browser(&url) {
                    eprintln!("tamra: could not start a browser ({error}); open the address above");
                }
            }
        }
        Way::Background(place) => place.announce(&address)?,
    }
    let unused = async {
        match way {
            Way::Terminal { .. } => std::future::pending().await,
            Way::Background(_) => app::unused(host.pages(), app::IDLE_LIMIT).await,
        }
    };

    // Waits for the end beside the server and not inside it: an open connection must not delay
    // the exit, and leaving this function removes the snapshot.
    let app = server::router(host.clone(), address.port, address.token);
    let result = tokio::select! {
        result = async { axum::serve(listener, app).await } => result,
        () = stop_signal() => Ok(()),
        () = host.asked_to_quit() => Ok(()),
        () = unused => {
            tracing::info!("no page is open any more");
            Ok(())
        }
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
