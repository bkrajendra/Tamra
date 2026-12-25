import type { Project } from './api';
import { Dialog } from './Dialog';
import { Rows } from './facts';
import { Logo } from './Logo';
import { shortcut } from './menus';

export function Shortcuts({ onClose }: { onClose: () => void }) {
  const keys: [string, string][] = [
    [shortcut('O'), 'Open a project'],
    [shortcut('K'), 'Find a part'],
    [shortcut('B'), 'Show or hide the left panel'],
    ['1, 2, 3', 'Schematic, PCB, 3D'],
    ['V, H', 'Select tool, pan tool'],
    ['+, -, F', 'Zoom in, zoom out, fit (with the drawing in focus)'],
    ['Arrows', 'Move the drawing, or go through the sheets'],
    ['Esc', 'Clear the selection'],
  ];
  return (
    <Dialog title="Keyboard shortcuts" onClose={onClose}>
      <dl className="keys">
        {keys.map(([key, what]) => (
          <div key={key}>
            <dt>
              <kbd>{key}</kbd>
            </dt>
            <dd>{what}</dd>
          </div>
        ))}
      </dl>
      <p className="quiet">
        Drag to move a drawing and scroll to zoom. In 3D, drag to turn, scroll to zoom, and drag with the right
        button to move.
      </p>
    </Dialog>
  );
}

interface AboutProps {
  version: string;
  exporter: Project['exporter'];
  onClose: () => void;
}

export function About({ version, exporter, onClose }: AboutProps) {
  return (
    <Dialog title="About Tamra" onClose={onClose}>
      <div className="brand">
        <Logo size={48} />
        <div>
          <strong>Tamra</strong>
          <small>Version {version}</small>
        </div>
      </div>
      <Rows
        rows={[
          ['Drawn by', exporter.state === 'available' ? `${exporter.name} ${exporter.version}` : 'KiCad was not found'],
          ['Licence', 'GPL-3.0-or-later'],
        ]}
      />
      <p className="quiet">Tamra only reads your projects. It never changes them.</p>
    </Dialog>
  );
}
