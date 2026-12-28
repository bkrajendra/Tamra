import { CircuitBoard, Cpu, FolderOpen, Plus } from 'lucide-react';
import type { Projects } from './App';
import type { Found } from './api';
import { Logo } from './Logo';
import { placeOf } from './paths';

interface Props {
  projects: Projects;
  opening: boolean;
  kicad: Found;
  onSample: () => void;
  onAbout: () => void;
}

/** What is shown while no project is open. */
export function Welcome({ projects, opening, kicad, onSample, onAbout }: Props) {
  const { recent } = projects;
  const missing = kicad.state === 'missing';
  return (
    <main className="welcome">
      <section className="card" aria-labelledby="welcome-heading">
        <div className="brand">
          <Logo size={48} />
          <div>
            <h1 id="welcome-heading">Tamra</h1>
            <p>AI-EDA Platform</p>
          </div>
        </div>
        {missing && (
          <p className="notice">
            KiCad was not found, so projects cannot be drawn yet.{' '}
            <button type="button" className="link" onClick={projects.settings}>
              Set it up
            </button>
          </p>
        )}
        <div className="choices">
          <button type="button" className={missing ? 'button' : 'button main'} disabled={opening} onClick={projects.make}>
            <Plus size={18} aria-hidden="true" />
            New project
          </button>
          <button type="button" className="button" disabled={opening} onClick={projects.choose}>
            <FolderOpen size={18} aria-hidden="true" />
            Open project
          </button>
          <button type="button" className={missing ? 'button main' : 'button'} disabled={opening} onClick={onSample}>
            <CircuitBoard size={18} aria-hidden="true" />
            See a sample board
          </button>
        </div>
        {recent.length > 0 && (
          <>
            <h2>Recent projects</h2>
            <ul aria-busy={opening}>
              {recent.map((path) => {
                const { name, folder } = placeOf(path);
                return (
                  <li key={path}>
                    <button type="button" className="row recent" disabled={opening} title={path} onClick={() => projects.open(path)}>
                      <Cpu size={18} aria-hidden="true" />
                      <span>
                        {name}
                        <small>{folder}</small>
                      </span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </>
        )}
        <div className="links">
          <button type="button" className="link" onClick={projects.settings}>
            Settings
          </button>
          <button type="button" className="link" onClick={onAbout}>
            About Tamra
          </button>
          <button type="button" className="link" onClick={projects.quit}>
            Quit Tamra
          </button>
        </div>
      </section>
    </main>
  );
}
