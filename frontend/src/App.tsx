import { useCallback, useEffect, useState } from 'react';
import { About } from './About';
import { changeSettings, closeProject, makeProject, openProject, quit, readRecent, readSample, type Project } from './api';
import { saveFrame } from './controls';
import { NewProject, type Wish } from './NewProject';
import { OpenProject } from './OpenProject';
import { Dialog } from './Dialog';
import { besides } from './paths';
import { SettingsDialog } from './SettingsDialog';
import { Setup, Splash } from './Setup';
import { TOOLS } from './tools';
import { Version } from './Updates';
import { Unsaved } from './Unsaved';
import { useHost } from './useHost';
import { Welcome } from './Welcome';
import { Workspace } from './Workspace';

/** What the workspace can do about which project is open. */
export interface Projects {
  recent: string[];
  /** Asks for the list again, which other pages can have changed. */
  refresh: () => void;
  /** Asks for a new one. */
  make: () => void;
  choose: () => void;
  open: (path: string) => void;
  close: () => void;
  settings: () => void;
  quit: () => void;
}

/** So long the first start shows what is looked for, also when all is found at once. */
const SPLASH_MS = 1500;

export function App() {
  const { host, error } = useHost();
  const [stopped, setStopped] = useState(false);
  const [about, setAbout] = useState(false);
  const [settings, setSettings] = useState(false);
  /** What waits until the user agrees to stop the agent. */
  const [waiting, setWaiting] = useState<(() => void) | null>(null);
  const [sample, setSample] = useState<Project | null>(null);
  const [introduced, setIntroduced] = useState(false);
  useEffect(() => {
    const timer = window.setTimeout(() => setIntroduced(true), SPLASH_MS);
    return () => window.clearTimeout(timer);
  }, []);
  /** The window that is open. */
  const [choosing, setChoosing] = useState<'open' | 'new' | null>(null);
  /** What the chat of a project that was just made begins with. */
  const [begin, setBegin] = useState<{ path: string; prompt: string } | null>(null);
  const [opening, setOpening] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [recent, setRecent] = useState<string[]>([]);
  const refresh = useCallback(() => void readRecent().then(setRecent, () => {}), []);
  const id = host?.open?.id;
  useEffect(() => {
    if (host) refresh();
    // Only when another project is open, not at each of its changes.
  }, [host === null, id, refresh]);

  if (stopped) return <main className="message" role="status">Tamra has stopped. You can close this page.</main>;
  if (!host) return error ? <main className="message" role="alert">{error}</main> : <Splash tools={null} />;
  const { open, tools } = host;
  const first = !host.settings.setupDone;
  if (!open && (TOOLS.some(({ id }) => tools[id].state === 'searching') || (first && !introduced))) {
    return <Splash tools={tools} />;
  }
  const working = host.agent !== null && host.agent.state !== 'ready' && host.agent.state !== 'ended';
  const busy = working || host.review !== null;
  const unsaved = host.agent?.unsaved ?? [];
  /** Does it at once, or after asking when that would cut an agent's work short or lose it. */
  const ending = (work: (stop: boolean) => void) => (busy || unsaved.length > 0 ? setWaiting(() => () => work(true)) : work(false));
  /** Goes on in another project, or shows why not in the window for that. */
  const goOn = (window: 'open' | 'new', work: Promise<void>) => {
    setOpening(true);
    setProblem(null);
    work
      .then(
        () => {
          setChoosing(null);
          setSample(null);
        },
        (failure: Error) => {
          setProblem(failure.message);
          setChoosing(window);
        },
      )
      .finally(() => setOpening(false));
  };
  const make = async ({ name, folder, prompt, wishes, page, fab }: Wish, stop: boolean) => {
    // Whoever fills in a title block wants to see it.
    if (page) saveFrame(true);
    const path = await makeProject(name, folder, wishes, page, fab, stop);
    setBegin(prompt ? { path, prompt } : null);
  };
  const ask = (window: 'open' | 'new') => {
    setProblem(null);
    setChoosing(window);
  };
  const projects: Projects = {
    recent,
    refresh,
    make: () => ask('new'),
    choose: () => ask('open'),
    open: (path) => ending((stop) => goOn('open', openProject(path, stop))),
    close: () => (sample ? setSample(null) : ending((stop) => void closeProject(stop).catch(() => {}))),
    settings: () => setSettings(true),
    quit: () => ending((stop) => void quit(stop).then(() => setStopped(true), () => {})),
  };
  const version = <Version version={host.version} update={host.update} quiet={settings} onSettings={projects.settings} />;
  const near = open?.path ?? recent[0];
  return (
    <>
      {open ? (
        <Workspace
          key={`${open.id} ${open.path}`}
          project={open.project}
          flow={open.flow}
          path={open.path}
          tools={tools}
          onAbout={() => setAbout(true)}
          error={error}
          projects={projects}
          version={version}
          chat={host.settings.chat}
          agent={host.agent}
          review={host.review}
          begin={begin?.path === open.path ? begin.prompt : null}
          onBegun={() => setBegin(null)}
        />
      ) : sample ? (
        <Workspace
          key="sample"
          project={sample}
          path=""
          sample
          tools={tools}
          onAbout={() => setAbout(true)}
          error={error}
          projects={projects}
          version={version}
        />
      ) : first ? (
        <Setup tools={tools} settings={host.settings} onDone={() => void changeSettings({ setupDone: true }).catch(() => {})} />
      ) : (
        <Welcome
          projects={projects}
          opening={opening}
          kicad={tools.kicad}
          onSample={() => void readSample().then(setSample, () => {})}
          onAbout={() => setAbout(true)}
        />
      )}
      {!open && !sample && <div className="corner">{version}</div>}
      {settings && <SettingsDialog host={host} onClose={() => setSettings(false)} />}
      {about && (
        <About version={host.version} build={host.build} tools={tools} onClose={() => setAbout(false)} />
      )}
      {choosing === 'new' && (
        <NewProject
          start={near ? besides(near) : null}
          problem={problem}
          making={opening}
          chat={host.settings.chat}
          canDesign={tools.kicadAi.state !== 'missing'}
          onSettings={projects.settings}
          onChange={() => setProblem(null)}
          onMake={(wish) => ending((stop) => goOn('new', make(wish, stop)))}
          onClose={() => setChoosing(null)}
        />
      )}
      {choosing === 'open' && (
        <OpenProject
          start={near ? besides(near) : null}
          problem={problem}
          opening={opening}
          onBrowse={() => setProblem(null)}
          onOpen={projects.open}
          onClose={() => setChoosing(null)}
        />
      )}
      {waiting && unsaved.length > 0 && (
        <Unsaved
          files={unsaved}
          onAnswer={(lose) => {
            setWaiting(null);
            if (lose) waiting();
          }}
        />
      )}
      {waiting && unsaved.length === 0 && (
        <Dialog title="The assistant is still working" className="sure" onClose={() => setWaiting(null)}>
          <p>This stops it. What it has changed so far stays as it is.</p>
          <div className="buttons">
            <button type="button" className="button" onClick={() => setWaiting(null)}>
              Let it work
            </button>
            <button
              type="button"
              className="button main"
              onClick={() => {
                setWaiting(null);
                waiting();
              }}
            >
              Stop it and go on
            </button>
          </div>
        </Dialog>
      )}
    </>
  );
}
