import { useEffect, useState } from 'react';
import { readText, type Tools } from './api';
import { Dialog } from './Dialog';
import { Rows } from './facts';
import { Logo } from './Logo';
import { HOME } from './menus';
import { KICAD_10_LIMITS, stateOf, TOOLS } from './tools';

interface Props {
  version: string;
  build: string | null;
  tools: Tools;
  onClose: () => void;
}

const Link = ({ to, children }: { to: string; children: string }) => (
  <a href={to} target="_blank" rel="noopener noreferrer">
    {children}
  </a>
);

export function About({ version, build, tools, onClose }: Props) {
  const [licences, setLicences] = useState(false);
  if (licences) return <Licences onClose={() => setLicences(false)} />;
  return (
    <Dialog title="About Tamra" className="about" onClose={onClose}>
      <div className="brand">
        <Logo size={48} />
        <div>
          <strong>Tamra</strong>
          <small>
            Version {version}
            {build && ` (${build.slice(0, 7)})`}
          </small>
        </div>
      </div>
      <div className="scroll">
        <p className="quiet">
          Tamra (ताम्र) means copper. It shows KiCad projects, and an AI assistant designs in them when you ask it to.
        </p>
        <Rows
          rows={[
            ['Source code', <Link to={HOME}>github.com/bkrajendra/Tamra</Link>],
            ['Changes', <Link to={`${HOME}/releases`}>Releases</Link>],
            ['Licence', <Link to={`${HOME}/blob/main/LICENSE`}>GPL-3.0-or-later</Link>],
          ]}
        />
        <h3>Works with</h3>
        <table className="tools">
          <thead>
            <tr>
              <th>Program</th>
              <th>On this computer</th>
              <th>Licence</th>
            </tr>
          </thead>
          <tbody>
            {TOOLS.map(({ id, name, what, licence, home }) => (
              <tr key={id}>
                <td title={what}>
                  <Link to={home}>{name}</Link>
                </td>
                <td>{stateOf(id, tools[id])}</td>
                <td>{licence}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {tools.kicad.state === 'ready' && tools.kicad.partial && <p className="quiet warn">{KICAD_10_LIMITS}</p>}
        <p className="quiet">
          These are separate programs by their own authors and are not part of Tamra. Tamra is not affiliated with or
          endorsed by the KiCad project.
        </p>
        <p className="quiet">
          The sample board is pic_programmer from KiCad’s demos, by the KiCad developers and contributors, under{' '}
          <Link to="https://creativecommons.org/licenses/by-sa/4.0/">CC BY-SA 4.0</Link>. Its 3D view was simplified.
        </p>
      </div>
      <div className="buttons">
        <button type="button" className="button" onClick={() => setLicences(true)}>
          Licences of included software
        </button>
      </div>
    </Dialog>
  );
}

/** The crates are listed only in the programs that are published. */
function Licences({ onClose }: { onClose: () => void }) {
  const [text, setText] = useState('Reading…');
  useEffect(() => {
    const crates = readText('/crates.md').catch(
      () => 'This copy was built from source. The Rust crates in it are listed in Cargo.lock.',
    );
    const web = readText('/licences.md').catch(() => 'The list for the web interface could not be read.');
    void Promise.all([crates, web]).then((parts) => setText(parts.join('\n\n')));
  }, []);
  return (
    <Dialog title="Licences of included software" className="about" onClose={onClose}>
      <pre className="licences" tabIndex={0}>
        {text}
      </pre>
    </Dialog>
  );
}
