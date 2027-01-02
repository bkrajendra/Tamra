// SPDX-License-Identifier: GPL-3.0-or-later
//! Which project is open. One Tamra shows one project at a time, or none, in all of its pages.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tamra_core::back::{BackError, Recovered};
use tamra_core::fab;
use tamra_core::model::{ProjectView, Status};
use tamra_kicad::pages;
use tamra_kicad::starter::Starter;
use tamra_kicad::Project;
use tokio::sync::{watch, Mutex, Notify};
use tokio::task::JoinSet;

use crate::agent::{self, refuse, Manager, Past, Refusal, Use};
use crate::bridge::{self, Bridge, Registered};
use crate::fabs;
use crate::flow::{self, Flow};
use crate::folders::shown;
use crate::orders::Orders;
use crate::recent::Recent;
use crate::render::{self, State};
use crate::settings::{Kept, Settings};
use crate::skills::offer::{Offer, Wanted};
use crate::skills::registry::{Choices, Found, Registry};
use crate::skills::resolver::{choose, Facts, Input};
use crate::skills::{roles, Id};
use crate::tools::{Tools, ToolsView};
use crate::update::{self, Updates};
use crate::watch::Watcher;

/// How long a KiCad may take to close its files after its user has ended.
const LET_GO: Duration = Duration::from_secs(3);

pub struct Host {
    port: u16,
    tools: Tools,
    recent: Recent,
    settings: Kept,
    updates: Updates,
    current: watch::Sender<Option<Arc<Open>>>,
    agents: Manager,
    skills: Arc<Registry>,
    /// How many pages follow what is open, and one more while an agent works.
    uses: watch::Sender<usize>,
    quit: Notify,
    /// How many projects were opened.
    opened: AtomicU64,
    /// Held while a project is opened or closed, so that this happens one at a time.
    running: Mutex<Option<Running>>,
}

/// The open project, for whoever answers a request about it.
pub struct Open {
    /// Tells it from every project opened before, the same one included.
    id: u64,
    path: String,
    pub state: Arc<State>,
    pub flow: Arc<Flow>,
    pub past: Arc<Past>,
    pub orders: Arc<Orders>,
    /// New for each project, so that a tool that reported on the last one cannot report on this.
    pub bridge: Bridge,
}

impl Open {
    /// The project's file.
    pub fn path(&self) -> &str {
        &self.path
    }
}

/// A page that follows what is open.
pub struct Page {
    pub host: Arc<Host>,
    _use: Use,
}

/// What works for the open project.
struct Running {
    tasks: JoinSet<()>,
    _registered: Option<Registered>,
}

/// What a page shows.
#[derive(Serialize)]
pub struct HostView {
    version: &'static str,
    /// The commit it was built from, where the build named it.
    build: Option<&'static str>,
    tools: ToolsView,
    settings: Settings,
    update: update::View,
    /// The conversation whose agent runs.
    agent: Option<agent::Status>,
    /// The review that runs beside it.
    review: Option<agent::Status>,
    open: Option<OpenView>,
}

#[derive(Serialize)]
struct OpenView {
    id: u64,
    path: String,
    project: ProjectView,
    flow: flow::View,
}

impl HostView {
    pub fn of(host: &Host, open: Option<&Open>) -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION"),
            build: option_env!("GITHUB_SHA"),
            tools: host.tools.view(),
            settings: host.settings.now(),
            update: host.updates.view(),
            agent: host.agents.status(),
            review: host.agents.review_status(),
            open: open.map(|o| {
                let project = o.state.view();
                OpenView {
                    id: o.id,
                    path: o.path.clone(),
                    flow: o.flow.view(&project, o.state.kicad()),
                    project,
                }
            }),
        }
    }
}

impl Host {
    pub fn new(
        port: u16,
        tools: Tools,
        recent: Recent,
        settings: Kept,
        updates: Updates,
        agents: agent::Store,
        skills: Registry,
    ) -> Self {
        tools.choose_kicad(settings.now().kicad_cli);
        let uses = watch::Sender::new(0);
        Self {
            port,
            tools,
            recent,
            settings,
            updates,
            current: watch::Sender::new(None),
            agents: Manager::new(agents, uses.clone()),
            skills: Arc::new(skills),
            uses,
            quit: Notify::new(),
            opened: AtomicU64::new(0),
            running: Mutex::new(None),
        }
    }

    /// Shows a project that nothing works for.
    #[cfg(test)]
    pub fn showing(state: Arc<State>, bridge: Bridge) -> Arc<Self> {
        let host = Self::new(
            0,
            Tools::nowhere(),
            Recent::nowhere(),
            Kept::nowhere(),
            Updates::off(),
            agent::Store::nowhere(),
            Registry::nowhere(),
        );
        host.current.send_replace(Some(Arc::new(Open {
            id: 1,
            path: String::new(),
            flow: Arc::new(Flow::with(state.dir(), "", None)),
            past: Arc::new(Past::new(state.clone(), None)),
            orders: Arc::new(Orders::new(state.clone(), None)),
            state,
            bridge,
        })));
        Arc::new(host)
    }

    pub fn current(&self) -> Option<Arc<Open>> {
        self.current.borrow().clone()
    }

    /// Told when another project is opened, or the open one is closed.
    pub fn changes(&self) -> watch::Receiver<Option<Arc<Open>>> {
        self.current.subscribe()
    }

    pub fn uses(&self) -> watch::Receiver<usize> {
        self.uses.subscribe()
    }

    /// Counts a page until the answer is dropped.
    pub fn page(self: &Arc<Self>) -> Page {
        Page {
            host: self.clone(),
            _use: Use::new(&self.uses),
        }
    }

    pub fn quit(&self) {
        self.quit.notify_one();
    }

    pub async fn asked_to_quit(&self) {
        self.quit.notified().await;
    }

    pub fn tools(&self) -> &Tools {
        &self.tools
    }

    pub fn agents(&self) -> &Manager {
        &self.agents
    }

    pub fn recent(&self) -> &Recent {
        &self.recent
    }

    pub fn updates(&self) -> &Updates {
        &self.updates
    }

    pub fn settings(&self) -> &Kept {
        &self.settings
    }

    fn skill_choices(&self) -> Choices {
        let settings = self.settings.now().skills;
        Choices {
            off: settings.off,
            folders: settings.folders,
        }
    }

    /// All skills there are, with those of the open project.
    pub async fn skills(&self) -> Found {
        let (skills, choices, open) = (self.skills.clone(), self.skill_choices(), self.current());
        let looking = move || skills.look(open.as_ref().map(|o| o.state.dir()), &choices, agent::now());
        tokio::task::spawn_blocking(looking).await.unwrap_or_default()
    }

    pub async fn skill_texts(&self, id: Id) -> Result<Vec<(String, String)>, Refusal> {
        let found = self.skills().await;
        let skills = self.skills.clone();
        let reading = move || match found.get(&id) {
            Some(skill) => skills.texts(skill).or_else(|why| refuse("changed-since", why)),
            None => refuse("not-found", "There is no such skill."),
        };
        let read = tokio::task::spawn_blocking(reading).await;
        read.unwrap_or_else(|e| refuse("start-failed", e.to_string()))
    }

    pub async fn skill_copy(&self, digest: String) -> Result<Vec<(String, String)>, Refusal> {
        let skills = self.skills.clone();
        let read = tokio::task::spawn_blocking(move || skills.copied(&digest)).await;
        let copied = read.unwrap_or_default();
        copied.map_or_else(|| refuse("not-found", "Tamra has no copy of this text any more."), Ok)
    }

    /// Allows this text of a skill of the open project, or none.
    pub async fn allow_skill(&self, name: String, digest: Option<String>) -> Result<(), Refusal> {
        let Some(open) = self.current() else {
            return refuse("not-found", "No project is open.");
        };
        let skills = self.skills.clone();
        let allowing = move || skills.allow(open.state.dir(), &name, digest.as_deref());
        let allowed = tokio::task::spawn_blocking(allowing).await;
        let allowed = allowed.unwrap_or_else(|e| Err(e.to_string()));
        allowed.or_else(|why| refuse("changed-since", why))
    }

    /// The skills for a message about the open project.
    pub async fn offer(&self, open: &Open, message: String, wanted: Wanted) -> Offer {
        let project = open.state.view();
        let stage = wanted.stage.or_else(|| open.flow.now(&project));
        // Where the message asks for it already, it need not be told twice.
        let rules = (stage == Some(flow::Id::Board)).then(|| open.flow.rules_to_set(&project));
        let rules = rules.flatten().filter(|rules| !message.contains(rules.trim_end()));
        let has_board = project.board.status != Status::Absent;
        let copper = project.board.items.iter().filter(|layer| layer.copper).count() as u32;
        let facts = Facts {
            copper_layers: (copper > 0).then_some(copper),
            has_board,
        };
        let (skills, choices) = (self.skills.clone(), self.skill_choices());
        let suggest = self.settings.now().skills.suggest;
        let dir = open.state.dir().to_owned();
        let choosing = move || {
            let found = skills.look(Some(&dir), &choices, agent::now());
            let input = Input {
                stage,
                message: &message,
                facts,
                attached: &wanted.attached,
                without: &wanted.without,
                role: &stage.map(roles::skills).unwrap_or_default(),
                suggest,
            };
            let choice = choose(&found, &input);
            Offer {
                found,
                choice,
                stage,
                attached: wanted.attached,
                rules,
            }
        };
        // A fault in here must not keep the user from asking.
        let chosen = tokio::task::spawn_blocking(choosing).await;
        chosen.unwrap_or_else(|error| {
            tracing::error!(%error, "skills could not be chosen");
            Offer::default()
        })
    }

    /// Lets go of copies of skills that no conversation refers to any more.
    pub async fn tidy_skills(self: Arc<Self>) {
        let tidying = move || self.skills.store().clean(&self.agents.skills_told(), agent::now());
        let _ = tokio::task::spawn_blocking(tidying).await;
    }

    /// Opens the project that `path` belongs to. If it cannot be opened, the one before stays.
    /// Gives the path of its file.
    pub async fn open(&self, path: &Path) -> Result<String, String> {
        let mut running = self.running.lock().await;
        let given = path.to_owned();
        // Looks at the files before they are read, so that no change falls in between.
        let (project, watcher, state, recovered) = tokio::task::spawn_blocking(move || {
            let project = Project::locate(&given).map_err(|e| e.to_string())?;
            let recovered = Past::recover(&project, bridge::state_dir().as_deref());
            let watcher = Watcher::new(&project.dir);
            let loaded = project.load(&Default::default()).map_err(|e| e.to_string())?;
            let state = Arc::new(State::new(project.clone(), &loaded));
            Ok::<_, String>((project, watcher, state, recovered))
        })
        .await
        .map_err(|e| e.to_string())??;
        let bridge = Bridge::new().map_err(|e| e.to_string())?;

        // Its unsaved changes still come over the bridge while it ends.
        self.agents.end().await;
        if let Some(Recovered::Finished(went) | Recovered::LeftAlone(went)) = recovered {
            self.agents.went_back(&went);
        }
        if let Some(mut old) = running.take() {
            old.tasks.shutdown().await;
        }
        let mut tasks = JoinSet::new();
        tasks.spawn(render::keep_drawn(state.clone(), self.tools.kicad()));
        tasks.spawn(render::watch_publishers(state.clone()));
        tasks.spawn(render::keep_checked(state.clone()));
        tasks.spawn(render::keep_scene(state.clone()));
        let flow = Arc::new(Flow::new(&project.dir, &project.name));
        tasks.spawn(flow::keep_known(flow.clone(), state.clone()));
        let watched = state.clone();
        tasks.spawn(watcher.run(move || watched.files_changed()));

        // Shown before it is registered: a tool may answer the registration at once.
        let path = shown(&project.main_file());
        self.recent.add(&path);
        let id = self.opened.fetch_add(1, Ordering::Relaxed) + 1;
        let past = Arc::new(Past::new(state.clone(), bridge::state_dir().as_deref()));
        let orders = Arc::new(Orders::new(state.clone(), bridge::state_dir().as_deref()));
        self.current.send_replace(Some(Arc::new(Open {
            id,
            path: path.clone(),
            past,
            orders,
            state,
            flow,
            bridge: bridge.clone(),
        })));
        *running = Some(Running {
            tasks,
            _registered: self.register(bridge, project).await,
        });
        Ok(path)
    }

    /// Makes the project `name` in `folder` and opens it. Gives the path of its file.
    pub async fn create(
        &self,
        folder: PathBuf,
        name: String,
        wishes: Option<String>,
        page: Option<pages::Wanted>,
        fab: Option<String>,
    ) -> Result<String, String> {
        let making = tokio::task::spawn_blocking(move || {
            let fab = fab.as_deref().map(fabs::find).transpose()?;
            let mut made = Starter::create(&folder, name.trim(), wishes.as_deref(), page)?;
            if let Some(fab) = fab {
                if let Err(why) = made.add(fab::KEPT, &fab.text()?) {
                    made.remove();
                    return Err(why);
                }
            }
            Ok(made)
        });
        let made = making.await.map_err(|e| e.to_string())??;
        match self.open(made.dir()).await {
            Ok(path) => Ok(path),
            Err(why) => {
                let _ = tokio::task::spawn_blocking(move || made.remove()).await;
                Err(why)
            }
        }
    }

    /// Changes the page settings in the files of the open project. Whoever has the schematic open
    /// would write the old ones again, so an assistant at rest is ended, which goes on when asked.
    pub async fn change_pages(
        &self,
        open: Arc<Open>,
        change: impl FnOnce(&Project) -> Result<(), String> + Send + 'static,
    ) -> Result<(), String> {
        // Neither opens nor closes a project meanwhile.
        let _running = self.running.lock().await;
        if !self.current().is_some_and(|now| Arc::ptr_eq(&now, &open)) {
            return Err("Another project was opened meanwhile.".to_owned());
        }
        if self.agents.is_busy() {
            return Err("The assistant is still working. Wait until it is done, or stop it.".to_owned());
        }
        let unsaved = self.agents.unsaved();
        if !unsaved.is_empty() {
            return Err(agent::not_saved(&unsaved));
        }
        if open.state.view().schematic.unsaved {
            return Err("The schematic has changes that are not saved. Save them first.".to_owned());
        }
        self.end_agent(&open).await;
        let project = open.state.project().clone();
        let changing = tokio::task::spawn_blocking(move || change(&project));
        changing.await.unwrap_or_else(|e| Err(e.to_string()))?;
        open.state.files_changed();
        Ok(())
    }

    async fn end_agent(&self, open: &Open) {
        if self.agents.status().is_some() {
            self.agents.end().await;
            // The KiCad that it used takes a moment to let go of the files.
            let started = tokio::time::Instant::now();
            while open.state.project().held_by_kicad().is_some() && started.elapsed() < LET_GO {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }

    /// Puts the files of the open project back to what they were before a turn. `discard` agrees to
    /// lose what the assistant has not saved, and `anyway` to undo later changes of others too.
    pub async fn go_back(&self, open: Arc<Open>, id: u64, discard: bool, anyway: bool) -> Result<(), Refusal> {
        let _running = self.running.lock().await;
        if !self.current().is_some_and(|now| Arc::ptr_eq(&now, &open)) {
            return refuse("other-project", "Another project was opened meanwhile.");
        }
        if self.agents.is_busy() {
            return refuse(
                "turn-running",
                "The assistant is still working. Wait until it is done, or stop it.",
            );
        }
        let unsaved = self.agents.unsaved();
        if !unsaved.is_empty() && !discard {
            return refuse("unsaved-work", agent::not_saved(&unsaved));
        }
        self.end_agent(&open).await;
        if let Some(file) = open.state.project().held_by_kicad() {
            return refuse(
                "open-in-kicad",
                format!(
                    "{file} is open in KiCad. Close it there first. \
                     If KiCad is not running, delete the file ~{file}.lck beside it."
                ),
            );
        }
        let went = open.past.go_back(id, anyway).await;
        open.state.files_changed();
        match went {
            Ok(went) => {
                self.agents.went_back(&went);
                Ok(())
            }
            Err(why @ BackError::Gone) => refuse("not-found", why.to_string()),
            Err(why @ BackError::Changed(_)) => refuse("changed-since", why.to_string()),
            Err(why @ BackError::Failed(_)) => refuse("start-failed", why.to_string()),
        }
    }

    /// Has an assistant review a copy of the open project, as it is saved.
    pub async fn review(
        &self,
        open: Arc<Open>,
        provider: &str,
        model: Option<String>,
    ) -> Result<agent::ConversationView, Refusal> {
        let _running = self.running.lock().await;
        if !self.current().is_some_and(|now| Arc::ptr_eq(&now, &open)) {
            return refuse("other-project", "Another project was opened meanwhile.");
        }
        let project = open.state.view();
        if project.schematic.unsaved || project.board.unsaved {
            return refuse(
                "unsaved-work",
                "The design has changes that are not saved. Save them first, because a review is about the saved files.",
            );
        }
        let copy = open.past.copy().await;
        let copy = copy.or_else(|why| refuse("start-failed", format!("The design could not be copied: {why}")))?;
        let servers = self.tools.servers();
        self.agents
            .review(open.state.dir(), provider, model, copy, servers, open.past.clone())
            .await
    }

    /// Lets go of all that the open project could go back to.
    pub async fn clear_history(&self, open: Arc<Open>) -> Result<(), Refusal> {
        let _running = self.running.lock().await;
        // A turn began with an entry, and ends with it.
        if self.agents.is_busy() {
            return refuse(
                "turn-running",
                "The assistant is still working. Wait until it is done, or stop it.",
            );
        }
        open.past.clear().await.or_else(|why| refuse("start-failed", why))
    }

    pub async fn close(&self) {
        let mut running = self.running.lock().await;
        self.agents.end().await;
        self.current.send_replace(None);
        if let Some(mut old) = running.take() {
            old.tasks.shutdown().await;
        }
    }

    /// Without a registration only live changes are missed.
    async fn register(&self, bridge: Bridge, project: Project) -> Option<Registered> {
        let port = self.port;
        let register = move || {
            let dir = bridge::registration_dir()?;
            bridge
                .register(&dir, port, &project)
                .inspect_err(|error| tracing::warn!(dir = %dir.display(), %error, "live changes are off"))
                .ok()
        };
        tokio::task::spawn_blocking(register).await.ok().flatten()
    }
}
