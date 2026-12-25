import { useCallback, useEffect, useState } from 'react';
import { About } from './About';
import { closeProject, openProject, quit, readRecent } from './api';
import { OpenProject } from './OpenProject';
import { besides } from './paths';
import { useHost } from './useHost';
import { Welcome } from './Welcome';
import { Workspace } from './Workspace';

/** What the workspace can do about which project is open. */
export interface Projects {
  recent: string[];
  /** Asks for the list again, which other pages can have changed. */
  refresh: () => void;
  choose: () => void;
  open: (path: string) => void;
  close: () => void;
  quit: () => void;
}

export function App() {
  const { host, error } = useHost();
  const [stopped, setStopped] = useState(false);
  const [about, setAbout] = useState(false);
  const [choosing, setChoosing] = useState(false);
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
  if (!host) {
    return (
      <main className="message" role={error ? 'alert' : 'status'}>
        {error ?? 'Starting…'}
      </main>
    );
  }
  const projects: Projects = {
    recent,
    refresh,
    choose: () => {
      setProblem(null);
      setChoosing(true);
    },
    open: (path) => {
      setOpening(true);
      setProblem(null);
      openProject(path)
        .then(
          () => setChoosing(false),
          (failure: Error) => {
            setProblem(failure.message);
            setChoosing(true);
          },
        )
        .finally(() => setOpening(false));
    },
    close: () => void closeProject().catch(() => {}),
    quit: () => void quit().then(() => setStopped(true), () => {}),
  };
  const { open } = host;
  const near = open?.path ?? recent[0];
  return (
    <>
      {open ? (
        <Workspace
          key={`${open.id} ${open.path}`}
          project={open.project}
          path={open.path}
          tools={host.tools}
          onAbout={() => setAbout(true)}
          error={error}
          projects={projects}
        />
      ) : (
        <Welcome recent={recent} opening={opening} onChoose={projects.choose} onOpen={projects.open} onAbout={() => setAbout(true)} onQuit={projects.quit} />
      )}
      {about && (
        <About version={host.version} build={host.build} tools={host.tools} onClose={() => setAbout(false)} />
      )}
      {choosing && (
        <OpenProject
          start={near ? besides(near) : null}
          problem={problem}
          opening={opening}
          onBrowse={() => setProblem(null)}
          onOpen={projects.open}
          onClose={() => setChoosing(false)}
        />
      )}
    </>
  );
}
