import { Cpu, FolderOpen } from 'lucide-react';
import { Logo } from './Logo';
import { placeOf } from './paths';

interface Props {
  recent: string[];
  opening: boolean;
  onChoose: () => void;
  onOpen: (path: string) => void;
  onAbout: () => void;
  onQuit: () => void;
}

/** What is shown while no project is open. */
export function Welcome({ recent, opening, onChoose, onOpen, onAbout, onQuit }: Props) {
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
        <button type="button" className="button main" disabled={opening} onClick={onChoose}>
          <FolderOpen size={18} aria-hidden="true" />
          Open project
        </button>
        {recent.length > 0 && (
          <>
            <h2>Recent projects</h2>
            <ul aria-busy={opening}>
              {recent.map((path) => {
                const { name, folder } = placeOf(path);
                return (
                  <li key={path}>
                    <button type="button" className="row recent" disabled={opening} title={path} onClick={() => onOpen(path)}>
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
          <button type="button" className="link" onClick={onAbout}>
            About Tamra
          </button>
          <button type="button" className="link" onClick={onQuit}>
            Quit Tamra
          </button>
        </div>
      </section>
    </main>
  );
}
