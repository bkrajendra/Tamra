import type { Activity, Project } from './api';

const OUTCOME = { verified: 'Verified', applied: 'Applied, not verified', failed: 'Failed' } as const;
const KEPT = { unsaved: 'Unsaved', saved: 'Saved', discarded: 'Discarded' } as const;

function time(at: string): string {
  const date = new Date(at);
  return Number.isNaN(date.getTime()) ? '' : date.toLocaleTimeString([], { hour12: false });
}

interface Props {
  live: Project['live'];
  onShow: (document: Activity['document']) => void;
}

/** What the connected design tools did, newest first. */
export function ActivityList({ live, onShow }: Props) {
  return (
    <section className="card activity" aria-labelledby="activity-heading">
      <div className="heading">
        <h2 id="activity-heading">AI activity</h2>
      </div>
      {live.activity.length === 0 ? (
        <p className="quiet">
          {live.connection === 'connected'
            ? 'Nothing has been changed yet.'
            : 'No AI assistant is connected. Changes made through kicad-ai-mcp show here.'}
        </p>
      ) : (
        <ol>
          {live.activity.map((a) => (
            <li key={a.id}>
              <button type="button" className="entry" onClick={() => onShow(a.document)}>
                <span className="what">{a.summary || a.tool}</span>
                <span className="number">{time(a.at)}</span>
                <span className="outcome" data-status={a.status}>
                  {a.document === 'board' ? 'PCB' : 'Schematic'} · {OUTCOME[a.status]}
                  {a.status !== 'failed' && ` · ${KEPT[a.kept]}`}
                </span>
                {a.objects.length > 0 && <span className="objects">{a.objects.join(', ')}</span>}
              </button>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}
