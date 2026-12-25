import { X } from 'lucide-react';
import { useState } from 'react';
import { changeSettings, lookForUpdate, startUpdate, type Settings, type NewVersion } from './api';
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

/** Tells of a new version, how its installation goes, and how that ended. */
export function UpdateNotice({ update }: { update: NewVersion }) {
  const [closed, setClosed] = useState<string | null>(null);
  const text = describe(update);
  if (!['available', 'working', 'failed', 'updated'].includes(update.state) || closed === text) return null;
  return (
    <aside className="card update" role={update.state === 'failed' ? 'alert' : 'status'}>
      <span className={update.state === 'failed' ? 'bad' : ''}>{text}</span>
      {(update.state === 'available' || update.state === 'updated') && <Notes version={update.version} />}
      {update.state === 'available' && <UpdateButton />}
      {update.state === 'failed' && (
        <a href={`${HOME}/releases/latest`} target="_blank" rel="noopener noreferrer">
          Download it
        </a>
      )}
      {update.state !== 'working' && (
        <button type="button" className="icon" aria-label="Close" title="Close" onClick={() => setClosed(text)}>
          <X size={16} aria-hidden="true" />
        </button>
      )}
    </aside>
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
            Look for a new version on GitHub once a day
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
