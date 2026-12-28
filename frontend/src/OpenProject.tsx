import { Dialog } from './Dialog';
import { Folders } from './Folders';

interface Props {
  /** The folder, or a file in it, to begin with. */
  start: string | null;
  /** Why the last project could not be opened. */
  problem: string | null;
  opening: boolean;
  onBrowse: () => void;
  onOpen: (path: string) => void;
  onClose: () => void;
}

/** Chooses a project on this computer. */
export function OpenProject({ start, problem, opening, onBrowse, onOpen, onClose }: Props) {
  return (
    <Dialog title="Open project" className="open-project" onClose={onClose}>
      <Folders start={start} problem={problem} busy={opening} onBrowse={onBrowse} onOpen={onOpen} />
    </Dialog>
  );
}
