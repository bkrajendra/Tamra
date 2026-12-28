import { Dialog } from './Dialog';

interface Props {
  files: string[];
  onAnswer: (lose: boolean) => void;
}

/** Asks before changes are lost that only the assistant's own KiCad holds. */
export function Unsaved({ files, onAnswer }: Props) {
  return (
    <Dialog title="Lose the unsaved changes?" className="sure" onClose={() => onAnswer(false)}>
      <p>
        The assistant has not saved its changes to {files.join(', ')}. This ends it, and they are lost. To keep them, go back and
        choose “Save” in the chat.
      </p>
      <div className="buttons">
        <button type="button" className="button danger" onClick={() => onAnswer(true)}>
          Lose them and go on
        </button>
        <button type="button" className="button main" onClick={() => onAnswer(false)}>
          Go back
        </button>
      </div>
    </Dialog>
  );
}
