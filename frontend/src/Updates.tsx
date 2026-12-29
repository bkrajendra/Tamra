import { X } from 'lucide-react';
import { useRef, useState } from 'react';
import { changeSettings, lookForUpdate, startUpdate, type Settings, type NewVersion } from './api';
import { readCookie, writeCookie } from './cookie';
import { HOME } from './menus';

const notesOf = (version: string) => `${HOME}/releases/tag/v${version}`;

const Notes = ({ version }: { version: string }) => (
  <a href={notesOf(version)} target="_blank" rel="noopener noreferrer">
    What’s new
  </a>
);

function describe(update: NewVersion): string {
  switch (update.state) {
    case 'off':
      return 'This copy was built from source, so it does not update itself.';
    case 'unknown':
      return '';
    case 'checking':
      return 'Looking for a new version…';
    case 'newest':
      return 'This is the newest version.';
    case 'available':
      return `Tamra ${update.version} is available.`;
    case 'working':
      return `${update.step}${update.version && ` Tamra ${update.version}`}…`;
    case 'failed':
      return update.message;
    case 'updated':
      return `Tamra was updated to ${update.version}.`;
  }
}

const COOKIE = 'tamra_update';

/** Names what was closed. Only a new version is remembered for the next start, in letters a cookie can hold. */
function nameOf(update: NewVersion): string {
  if (update.state === 'available') return update.version.replaceAll('.', '_');
  // Closed once, it stays closed through all its steps.
  return update.state === 'working' ? 'working' : describe(update);
}

interface VersionProps {
  version: string;
  update: NewVersion;
  /** Holds the message back while something else tells the same. */
  quiet: boolean;
  /** Where to look for a new version, while there is nothing to tell. */
  onSettings: () => void;
}

/** The version that runs. Tells above it of a new one, how its installation goes, and how that ended. */
export function Version({ version, update, quiet, onSettings }: VersionProps) {
  const [closed, setClosed] = useState(() => readCookie(COOKIE) ?? null);
  const button = useRef<HTMLButtonElement>(null);
  const text = describe(update);
  const tells = ['available', 'working', 'failed', 'updated'].includes(update.state);
  const open = tells && !quiet && closed !== nameOf(update);
  const close = () => {
    setClosed(nameOf(update));
    if (update.state === 'available') writeCookie(COOKIE, nameOf(update));
    button.current?.focus();
  };
  const label = [`Tamra ${version}`, tells && text].filter(Boolean).join('. ');
  return (
    <div
      className="version"
      onKeyDown={(e) => {
        if (e.key !== 'Escape' || !open) return;
        // Escape also clears what is picked, which is not meant here.
        e.stopPropagation();
        close();
      }}
    >
      <button
        ref={button}
        type="button"
        aria-label={label}
        title={label}
        aria-expanded={tells ? open : undefined}
        onClick={() => (!tells ? onSettings() : open ? close() : setClosed(null))}
      >
        v{version}
        {(update.state === 'available' || update.state === 'failed') && <span className="dot" data-state={update.state} />}
      </button>
      {open && (
        <aside className="card update" role={update.state === 'failed' ? 'alert' : 'status'}>
          <span className={update.state === 'failed' ? 'bad' : ''}>{text}</span>
          {(update.state === 'available' || update.state === 'updated') && <Notes version={update.version} />}
          {update.state === 'available' && <UpdateButton />}
          {update.state === 'failed' && (
            <a href={`${HOME}/releases/latest`} target="_blank" rel="noopener noreferrer">
              Download it
            </a>
          )}
          <button type="button" className="icon" aria-label="Close" title="Close" onClick={close}>
            <X size={16} aria-hidden="true" />
          </button>
        </aside>
      )}
    </div>
  );
}

function UpdateButton() {
  const [refused, setRefused] = useState<string | null>(null);
  return (
    <>
      <button
        type="button"
        className="button main"
        onClick={() => startUpdate().then(() => setRefused(null), (e: Error) => setRefused(e.message))}
      >
        Update and restart
      </button>
      {refused && <span className="bad">{refused}</span>}
    </>
  );
}

/** The part of the settings about new versions. */
export function UpdateSettings({ version, update, settings }: { version: string; update: NewVersion; settings: Settings }) {
  const busy = update.state === 'checking' || update.state === 'working';
  return (
    <section className="update-settings">
      <p>
        This is Tamra {version}. <span className={update.state === 'failed' ? 'bad' : ''}>{describe(update)}</span>{' '}
        {update.state === 'available' && <Notes version={update.version} />}
      </p>
      {update.state !== 'off' && (
        <>
          <label>
            <input
              type="checkbox"
              checked={settings.checkUpdates}
              onChange={(e) => void changeSettings({ checkUpdates: e.target.checked }).catch(() => {})}
            />
            Look for a new version on GitHub each time Tamra starts
          </label>
          <div className="start">
            {update.state === 'available' && <UpdateButton />}
            <button type="button" className="button" disabled={busy} onClick={() => void lookForUpdate().catch(() => {})}>
              Check now
            </button>
          </div>
        </>
      )}
    </section>
  );
}
