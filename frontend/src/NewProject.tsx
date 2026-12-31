import { useState } from 'react';
import type { WantedPages } from './api';
import { Dialog } from './Dialog';
import { FabChoice } from './FabChoice';
import { Folders } from './Folders';
import { PageForm, TemplateChoice } from './PageForm';
import { NEW_PAGE } from './pages';
import { WISHES, wishesText, type Wishes } from './wishes';

export interface Wish {
  name: string;
  /** The folder that gets the project's own folder. */
  folder: string;
  /** What the assistant is asked first. Empty for nothing. */
  prompt: string;
  /** What the user chose about it, for the assistant. */
  wishes: string | null;
  /** The page of its sheets, if the user chose anything about it. */
  page: WantedPages | null;
  /** The id of the fab profile, if one was chosen. */
  fab: string | null;
}

interface Props {
  /** The folder to begin with. */
  start: string | null;
  /** Why it could not be made. */
  problem: string | null;
  making: boolean;
  /** Whether there is a chat that takes the prompt. */
  chat: boolean;
  /** Whether kicad-ai-mcp is there, without which the assistant cannot change a design. */
  canDesign: boolean;
  onSettings: () => void;
  onChange: () => void;
  onMake: (wish: Wish) => void;
  onClose: () => void;
}

/** Asks for all that a new project needs. */
export function NewProject({ start, problem, making, chat, canDesign, onSettings, onChange, onMake, onClose }: Props) {
  const [name, setName] = useState('');
  const [prompt, setPrompt] = useState('');
  const [wishes, setWishes] = useState<Wishes>({});
  const [page, setPage] = useState<WantedPages | null>(null);
  const [fab, setFab] = useState('');
  const { settings, template } = page ?? NEW_PAGE;
  const [folder, setFolder] = useState<string | null>(null);
  const ready = name.trim() !== '' && folder !== null && !making;
  const chosen = WISHES.filter(({ id }) => wishes[id]?.trim()).length;
  const separator = folder?.includes('\\') ? '\\' : '/';
  return (
    <Dialog title="New project" className="open-project new-project" onClose={onClose}>
      <form
        id="new-project"
        onSubmit={(e) => {
          e.preventDefault();
          if (ready) onMake({ name: name.trim(), folder, prompt: chat ? prompt.trim() : '', wishes: chat ? wishesText(name.trim(), wishes) : null, page, fab: fab || null });
        }}
      >
        <label>
          Name
          <input
            type="text"
            className="field"
            autoFocus
            spellCheck={false}
            maxLength={64}
            value={name}
            onChange={(e) => {
              setName(e.target.value);
              onChange();
            }}
          />
        </label>
        {chat ? (
          <label>
            What do you want to build? (optional)
            <textarea
              className="field"
              rows={3}
              placeholder="A USB-C powered board with a temperature sensor and a status LED"
              value={prompt}
              onChange={(e) => setPrompt(e.target.value)}
            />
            <small>The assistant gets this as its first message. It asks before each change.</small>
          </label>
        ) : (
          <p>
            To begin with a prompt, turn on the chat in the{' '}
            <button type="button" className="link" onClick={onSettings}>
              settings
            </button>
            .
          </p>
        )}
        {chat && (
          <details className="wishes">
            <summary>
              More options
              {chosen > 0 && <span className="quiet-text"> ({chosen} chosen)</span>}
            </summary>
            <div>
              {WISHES.map((wish) => (
                <label key={wish.id}>
                  {wish.label}
                  {'options' in wish ? (
                    <select className="field" value={wishes[wish.id] ?? ''} onChange={(e) => setWishes({ ...wishes, [wish.id]: e.target.value })}>
                      <option value="">Not decided</option>
                      {wish.options.map((option) => (
                        <option key={option}>{option}</option>
                      ))}
                    </select>
                  ) : (
                    <input
                      type="text"
                      className="field"
                      maxLength={80}
                      placeholder={wish.placeholder}
                      value={wishes[wish.id] ?? ''}
                      onChange={(e) => setWishes({ ...wishes, [wish.id]: e.target.value })}
                    />
                  )}
                </label>
              ))}
              <small>Kept in the project as docs/preferences.md, where you can change them later.</small>
            </div>
          </details>
        )}
        <details className="wishes">
          <summary>
            Fab
            {fab && <span className="quiet-text"> (chosen)</span>}
          </summary>
          <div className="page-form">
            <FabChoice value={fab} onChoose={setFab} />
            <small>The project keeps the limits of this fab. Change it later with “Project settings” in the File menu.</small>
          </div>
        </details>
        <details className="wishes">
          <summary>
            Page settings
            {page && <span className="quiet-text"> (changed)</span>}
          </summary>
          <div className="page-form">
            <TemplateChoice settings={settings} template={template} onTemplate={(next) => setPage({ settings, template: next })} />
            <PageForm settings={settings} template={template} onSettings={(next) => setPage({ settings: next, template })} />
            <small>
              For all sheets of the schematic. Change them later with “Project settings” in the File menu, or for one sheet in its
              properties.
            </small>
          </div>
        </details>
        {chat && !canDesign && (
          <p>
            Without kicad-ai-mcp the assistant can only read and answer.{' '}
            <button type="button" className="link" onClick={onSettings}>
              Install it in the settings
            </button>
          </p>
        )}
      </form>
      <h3>Where</h3>
      <Folders start={start} problem={problem} busy={making} onBrowse={onChange} onFolder={setFolder} />
      <div className="buttons">
        <span className="quiet-text">
          {folder !== null && name.trim() !== '' && `Creates ${folder.replace(/[\\/]$/, '')}${separator}${name.trim()}`}
        </span>
        <button type="submit" form="new-project" className="button main" disabled={!ready}>
          {making ? 'Creating…' : 'Create project'}
        </button>
      </div>
    </Dialog>
  );
}
