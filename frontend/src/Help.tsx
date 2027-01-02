import { Dialog } from './Dialog';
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
    ['Esc', 'Clear the selection, or leave the full screen of the chat'],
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
        Drag to move a drawing and scroll to zoom. Double-click a part to open its details. In 3D, drag to turn, scroll to zoom, and drag with the right
        button, or with the pan tool, to move.
      </p>
    </Dialog>
  );
}
