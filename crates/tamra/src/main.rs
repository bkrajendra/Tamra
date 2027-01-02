// SPDX-License-Identifier: GPL-3.0-or-later
//! `tamra`: opens a KiCad project in the browser. It reads the project and never writes to it.
//! Only an agent that the user asks changes a project, with tools of its own.

mod agent;
mod app;
mod bridge;
mod checks;
mod datasheets;
mod fabs;
mod fetch;
mod flow;
mod folders;
mod host;
mod install;
mod json;
mod live;
mod orders;
mod recent;
mod render;
mod scene;
mod server;
mod settings;
mod skills;
mod tools;
mod update;
mod watch;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::{Args, Parser, Subcommand};
use tokio::net::TcpListener;

use app::{Address, Place};
use update::{Resume, Swapped, Updates};

#[derive(Parser)]
#[command(version, about = "Local, AI-first editor for KiCad projects")]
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
    /// Stop the Tamra that runs in the background
    Quit,
    /// What Tamra starts itself with, to run without a terminal
    #[command(hide = true)]
    Background {
        /// Go on where a Tamra ended for an update
        #[arg(long)]
        resume: bool,
    },
    /// The tools with which an assistant reads the datasheets of a project
    #[command(hide = true)]
    Datasheets { project: PathBuf },
    /// The program of the provider for tests
    #[cfg(debug_assertions)]
    #[command(hide = true)]
    FakeAgent {
        #[arg(long)]
        resume: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        sleep: bool,
    },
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
        Some(Command::Open(options)) => run(options, Way::Terminal { browser: true }, None),
        Some(Command::Serve(options)) => run(options, Way::Terminal { browser: false }, None),
        Some(Command::Quit) => app::quit().map_err(Into::into),
        Some(Command::Background { resume }) => background(resume),
        Some(Command::Datasheets { project }) => datasheets::serve(&project).map_err(Into::into),
        #[cfg(debug_assertions)]
        Some(Command::FakeAgent { resume, model, sleep }) => {
            agent::fake_program(resume, model, sleep);
            Ok(())
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tamra: {error}");
            ExitCode::FAILURE
        }
    }
}

type Outcome<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn background(resume: bool) -> Outcome {
    let Some(place) = Place::take()? else {
        // Another one was faster, and will be shown.
        return Ok(());
    };
    if cfg!(debug_assertions) {
        // Once, for tests/update.mjs: the Tamra that is started next works again.
        if let Some(file) = std::env::var_os("TAMRA_TEST_BREAK") {
            if std::fs::remove_file(file).is_ok() {
                return Err("broken for a test".into());
            }
        }
    }
    let before = if resume { Resume::take() } else { None };
    run(Options::default(), Way::Background(place), before)
}

/// Why Tamra ends.
enum End {
    Stopped,
    Updated(Swapped, Box<Resume>),
}

fn run(options: Options, way: Way, before: Option<Resume>) -> Outcome {
    let log = tracing_subscriber::fmt().with_env_filter(
        tracing_subscriber::EnvFilter::try_from_env("TAMRA_LOG").unwrap_or_else(|_| "tamra=info,warn".into()),
    );
    match &way {
        Way::Terminal { .. } => log.with_writer(std::io::stderr).init(),
        Way::Background(place) => log.with_ansi(false).with_writer(place.log()?).init(),
    }
    let runtime = tokio::runtime::Runtime::new()?;
    let result = runtime.block_on(serve(options, &way, before));
    // Ends every connection, so that the port is free.
    runtime.shutdown_timeout(Duration::from_secs(2));
    let result = match result {
        Ok(End::Updated(swapped, resume)) => {
            if matches!(way, Way::Terminal { .. }) {
                eprintln!("Tamra goes on in the background with the new version. To stop it, choose Quit Tamra in its File menu.");
            }
            drop(way);
            return update::hand_over(swapped, *resume)
                .inspect_err(|error| tracing::error!("{error}"))
                .map_err(Into::into);
        }
        Ok(End::Stopped) => Ok(()),
        Err(error) => Err(error),
    };
    if let (Err(error), Way::Background(_)) = (&result, &way) {
        tracing::error!("{error}");
    }
    result
}

async fn serve(options: Options, way: &Way, before: Option<Resume>) -> Outcome<End> {
    let updates = Updates::new(before.as_ref());
    let resumed = before.is_some();
    let (options, address) = match before {
        Some(Resume {
            address,
            project,
            kicad_cli,
            ..
        }) => {
            let options = Options {
                path: project,
                port: address.port,
                kicad_cli,
            };
            (options, Some(address))
        }
        None => (options, None),
    };
    let listener = bind(options.port, resumed).await?;
    let address = match address {
        Some(address) => address,
        None => Address {
            port: listener.local_addr()?.port(),
            token: server::new_token()?,
        },
    };

    let host = Arc::new(host::Host::new(
        address.port,
        tools::Tools::new(options.kicad_cli.iter().cloned().collect()),
        recent::Recent::of_user(),
        settings::Kept::of_user(),
        updates,
        agent::Store::of_user(),
        skills::registry::Registry::of_user(),
    ));
    tokio::spawn(host.clone().tidy_skills());
    let looking = host.clone();
    tokio::spawn(async move { looking.tools().check().await });
    if let Some(path) = &options.path {
        match host.open(path).await {
            // An update must not fail because a project is gone.
            Err(error) if resumed => tracing::warn!(error, "could not open the project again"),
            other => drop(other?),
        }
    }
    let looking = host.clone();
    tokio::spawn(async move { looking.updates().keep_looking(looking.settings().changes()).await });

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
            Way::Background(_) => app::unused(host.uses(), app::IDLE_LIMIT).await,
        }
    };

    // Waits for the end beside the server and not inside it: an open connection must not delay
    // the exit, and leaving this function removes the snapshot.
    let app = server::router(host.clone(), address.port, address.token.clone());
    let end = tokio::select! {
        result = async { axum::serve(listener, app).await } => result.map(|()| End::Stopped),
        () = stop_signal() => Ok(End::Stopped),
        () = host.asked_to_quit() => Ok(End::Stopped),
        () = unused => {
            tracing::info!("no page is open any more, and no agent works");
            Ok(End::Stopped)
        }
        swapped = host.updates().swapped() => {
            let project = host.current().map(|open| open.path().into());
            Ok(End::Updated(swapped, Box::new(Resume::new(address, project, options.kicad_cli))))
        }
    };
    host.close().await;
    Ok(end?)
}

/// After an update, the port of the Tamra before can take a moment to be free.
async fn bind(port: u16, patient: bool) -> std::io::Result<TcpListener> {
    let started = Instant::now();
    loop {
        match TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
            Err(_) if patient && started.elapsed() < Duration::from_secs(10) => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            result => return result,
        }
    }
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
