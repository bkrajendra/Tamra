import { ArrowUp, Cpu, Folder as FolderIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { readFolder, type Folder } from './api';

interface Props {
  /** The folder, or a file in it, to begin with. */
  start: string | null;
  /** Why the last project could not be opened or made. */
  problem: string | null;
  busy: boolean;
  /** Another folder is looked at, so that the problem is over. */
  onBrowse?: () => void;
  /** Told which folder is shown. */
  onFolder?: (path: string) => void;
  /** Opens a project. Without it only folders can be chosen. */
  onOpen?: (path: string) => void;
}

const isProjectFile = (path: string) => /\.kicad_(pro|sch|pcb)$/i.test(path);

/**
 * The folders of this computer and the projects in them. The browser's own file window would give
 * Tamra a copy of one file and not the place it is in, so the folders are listed here.
 */
export function Folders({ start, problem, busy, onBrowse, onFolder, onOpen }: Props) {
  const [asked, setAsked] = useState(start);
  const [folder, setFolder] = useState<Folder | null>(null);
  const [unread, setUnread] = useState<string | null>(null);
  const [typed, setTyped] = useState('');
  useEffect(() => {
    let done = false;
    readFolder(asked).then(
      (read) => {
        if (done) return;
        setFolder(read);
        setTyped(read.path);
        setUnread(null);
      },
      (error: Error) => {
        if (done) return;
        setUnread(error.message);
        // The project may have moved since it was opened. Then the choice begins in the user's folder.
        if (asked === start && start !== null) setAsked(null);
      },
    );
    return () => {
      done = true;
    };
  }, [asked, start]);
  const shown = folder?.path;
  useEffect(() => {
    if (shown !== undefined) onFolder?.(shown);
  }, [shown, onFolder]);
  const goTo = (path: string) => {
    onBrowse?.();
    setAsked(path);
  };
  const trouble = problem ?? unread;
  return (
    <>
      <form
        className="path-form"
        onSubmit={(e) => {
          e.preventDefault();
          const path = typed.trim().replace(/^"(.*)"$/, '$1');
          if (onOpen && isProjectFile(path)) onOpen(path);
          else if (path) goTo(path);
        }}
      >
        <button
          type="button"
          className="icon"
          aria-label="Folder above"
          title="Folder above"
          disabled={!folder?.parent}
          onClick={() => folder?.parent && goTo(folder.parent)}
        >
          <ArrowUp size={18} aria-hidden="true" />
        </button>
        <input
          type="text"
          className="field"
          aria-label={onOpen ? 'Path of a folder or project file' : 'Path of the folder'}
          spellCheck={false}
          value={typed}
          onChange={(e) => setTyped(e.target.value)}
        />
        <button type="submit" className="button">
          Go
        </button>
      </form>
      {folder && folder.places.length > 0 && (
        <div className="chips" role="group" aria-label="Places">
          {folder.places.map((p) => (
            <button key={p.path} type="button" aria-pressed={p.path === folder.path} onClick={() => goTo(p.path)}>
              {p.name}
            </button>
          ))}
        </div>
      )}
      {trouble && (
        <p className="quiet bad" role="alert">
          {trouble}
        </p>
      )}
      <div className="files" aria-busy={busy}>
        {folder && (
          <ul>
            {folder.projects.map((p) => (
              <li key={p.path}>
                <button type="button" className="row project-file" disabled={busy || !onOpen} onClick={() => onOpen?.(p.path)}>
                  <Cpu size={18} aria-hidden="true" />
                  <span>{p.name}</span>
                  <span className="number">{busy && onOpen ? 'Opening…' : 'KiCad project'}</span>
                </button>
              </li>
            ))}
            {folder.folders.map((f) => (
              <li key={f.path}>
                <button type="button" className="row" disabled={busy} onClick={() => goTo(f.path)}>
                  <FolderIcon size={18} aria-hidden="true" />
                  <span>{f.name}</span>
                </button>
              </li>
            ))}
          </ul>
        )}
        {folder && folder.projects.length + folder.folders.length === 0 && (
          <p className="quiet">No folders or KiCad projects here.</p>
        )}
      </div>
    </>
  );
}
