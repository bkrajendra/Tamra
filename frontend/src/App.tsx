import { useCallback, useState } from 'react';
import { ActivityList } from './ActivityList';
import { assetUrl, type Project, type Section, type Status } from './api';
import { Canvas, type Camera, type Picture } from './Canvas';
import { Layers } from './LayerList';
import { bottomFirst, shownAtFirst } from './layers';
import { BoardProperties, SheetProperties } from './Properties';
import { ancestors, Sheets } from './SheetList';
import { useProject } from './useProject';

type View = 'schematic' | 'board';

const VIEWS: { id: View; label: string }[] = [
  { id: 'schematic', label: 'Schematic' },
  { id: 'board', label: 'PCB' },
];

function describe(status: Status, thing: string): string {
  switch (status.state) {
    case 'absent':
      return `This project has no ${thing}.`;
    case 'rendering':
      return `KiCad is drawing the ${thing}…`;
    case 'failed':
      return status.message;
    case 'ready':
      return `Drawn in ${(status.exportMs / 1000).toFixed(1)} s`;
  }
}

interface Freshness {
  state: string;
  label: string;
  detail?: string;
}

/** Whether what is shown is saved, updating, out of date, or not there at all. */
function freshness(section: Section<unknown>, manySheets: boolean): Freshness | null {
  if (section.status.state === 'absent') return null;
  if (section.status.state === 'rendering') return { state: 'updating', label: 'Drawing…' };
  if (section.status.state === 'failed') return { state: 'stale', label: 'Failed' };
  if (section.update.state === 'stale') {
    return { state: 'stale', label: 'Out of date', detail: section.update.message };
  }
  if (section.update.state === 'updating') return { state: 'updating', label: 'Updating…' };
  if (!section.unsaved) return { state: 'saved', label: 'Saved' };
  return {
    state: 'unsaved',
    label: 'Unsaved changes',
    detail: manySheets ? 'Changes on other sheets than the first show once they are saved.' : undefined,
  };
}

const CONNECTION = { none: null, connected: 'AI connected', lost: 'AI connection lost' } as const;

function exporterLabel(exporter: Project['exporter']): string {
  switch (exporter.state) {
    case 'searching':
      return 'Looking for KiCad…';
    case 'available':
      return `${exporter.name} ${exporter.version}`;
    case 'missing':
      return 'KiCad unavailable';
  }
}

export function App() {
  const { project, error } = useProject();
  if (!project) {
    return (
      <main className="message" role={error ? 'alert' : 'status'}>
        {error ?? 'Opening the project…'}
      </main>
    );
  }
  return <Workspace project={project} error={error} />;
}

function Workspace({ project, error }: { project: Project; error: string | null }) {
  const { schematic, board } = project;
  const [view, setView] = useState<View>(schematic.status.state === 'absent' ? 'board' : 'schematic');
  const [sheetId, setSheetId] = useState<string | null>(null);
  // Until the person changes a layer, the choice follows what KiCad has drawn.
  const [chosen, setChosen] = useState<Set<string> | null>(null);
  const [showProperties, setShowProperties] = useState(() => window.matchMedia('(min-width: 901px)').matches);
  const [cameras, setCameras] = useState<Record<string, Camera>>({});

  const sheet = schematic.items.find((s) => s.id === sheetId) ?? schematic.items[0];
  const shown = chosen ?? shownAtFirst(board.items);
  const section: Section<unknown> = view === 'schematic' ? schematic : board;
  const { status } = section;
  const freshOf = {
    schematic: freshness(schematic, schematic.items.length > 1),
    board: freshness(board, false),
  };
  const fresh = freshOf[view];
  const connection = CONNECTION[project.live.connection];
  const showActivity = connection !== null || project.live.activity.length > 0;

  let key = 'board';
  let label = 'Board';
  let pictures: Picture[] = [];
  if (view === 'schematic' && sheet) {
    key = `sheet:${sheet.id}`;
    label = `Sheet ${sheet.name}`;
    if (sheet.asset) pictures = [{ id: sheet.id, src: assetUrl(sheet.asset), label }];
  } else if (view === 'board') {
    pictures = bottomFirst(board.items).flatMap((l) =>
      l.asset && shown.has(l.id) ? [{ id: l.id, src: assetUrl(l.asset), label: l.name }] : [],
    );
  }
  const onCamera = useCallback((camera: Camera) => setCameras((all) => ({ ...all, [key]: camera })), [key]);

  let empty: string | null = null;
  if (status.state !== 'ready') empty = describe(status, view === 'schematic' ? 'schematic' : 'board');
  else if (view === 'schematic' && !sheet?.asset) empty = 'KiCad wrote no drawing that is certainly this sheet.';
  else if (pictures.length === 0) empty = 'Choose a layer to show.';

  return (
    <div className={showActivity || showProperties ? 'app with-side' : 'app'}>
      <header>
        <strong className="brand">Tamra</strong>
        <span className="project">{project.name}</span>
        <nav aria-label="Views">
          {VIEWS.map((v) => (
            <button key={v.id} type="button" aria-pressed={view === v.id} onClick={() => setView(v.id)}>
              {v.label}
              {/* The view that is shown has its own label beside the buttons. */}
              {v.id !== view && freshOf[v.id] && freshOf[v.id]?.state !== 'saved' && (
                <span className="fresh" data-state={freshOf[v.id]?.state}>
                  {' '}
                  · {freshOf[v.id]?.label}
                </span>
              )}
            </button>
          ))}
        </nav>
        {fresh && (
          <span className="fresh" data-state={fresh.state} role="status" title={fresh.detail}>
            {fresh.label}
          </span>
        )}
        {connection && (
          <span className="connection" data-state={project.live.connection}>
            {connection}
          </span>
        )}
        <span className="exporter">{exporterLabel(project.exporter)}</span>
        <button
          type="button"
          className="toggle"
          aria-pressed={showProperties}
          onClick={() => setShowProperties(!showProperties)}
        >
          Properties
        </button>
      </header>

      <aside aria-label={view === 'schematic' ? 'Sheets' : 'Layers'}>
        <h2>{view === 'schematic' ? 'Sheets' : 'Layers'}</h2>
        {view === 'schematic' ? (
          <Sheets sheets={schematic.items} current={sheet} onSheet={setSheetId} />
        ) : (
          <Layers layers={board.items} shown={shown} drawn={status.state === 'ready'} onShown={setChosen} />
        )}
      </aside>

      <main>
        {view === 'schematic' && sheet && sheet.depth > 0 && (
          <nav className="path" aria-label="Sheet path">
            {ancestors(schematic.items, sheet).map((s) => (
              <span key={s.id}>
                <button type="button" onClick={() => setSheetId(s.id)}>
                  {s.name}
                </button>
                /
              </span>
            ))}
            <span aria-current="page">{sheet.name}</span>
          </nav>
        )}
        {empty !== null ? (
          <p className="message" role={status.state === 'failed' ? 'alert' : 'status'}>
            {empty}
          </p>
        ) : (
          <Canvas
            key={key}
            className={view}
            label={label}
            pictures={pictures}
            camera={cameras[key]}
            onCamera={onCamera}
          />
        )}
      </main>

      {(showActivity || showProperties) && (
        <div className="side">
          {showProperties &&
            (view === 'schematic' ? (
              <SheetProperties section={schematic} sheet={sheet} onSheet={setSheetId} />
            ) : (
              <BoardProperties section={board} />
            ))}
          {showActivity && <ActivityList live={project.live} onShow={setView} />}
        </div>
      )}

      <footer role="status">
        <span>{error ?? fresh?.detail ?? describe(status, view === 'schematic' ? 'schematic' : 'board')}</span>
        {section.snapshot && (
          <span className="number" title="Content hash of the files shown">
            Snapshot {section.snapshot.slice(0, 12)}
          </span>
        )}
      </footer>
    </div>
  );
}
