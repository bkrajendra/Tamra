import { useCallback, useState } from 'react';
import { ActivityList } from './ActivityList';
import { BoardScene, SceneFacts } from './BoardScene';
import {
  assetUrl,
  type BoardDetails,
  type Finding,
  type Part,
  type Point,
  type Project,
  type SchematicDetails,
  type Section,
  type Status,
  type ViewBox,
} from './api';
import { Canvas, type Camera, type Focus, type Picture } from './Canvas';
import { Checks, placesOf, FindingMarks } from './Checks';
import { boxOf, type Box } from './geometry';
import { Layers } from './LayerList';
import { bottomFirst, shownAtFirst } from './layers';
import { BoardOverlay, SheetOverlay } from './Overlay';
import { BoardProperties, SheetProperties } from './Properties';
import { Selected } from './Selected';
import { netOf, partBox, pickOnBoard, pickOnSheet, selectPart, type Selection } from './selection';
import { ancestors, Sheets } from './SheetList';
import { useDetails } from './useDetails';
import { useProject } from './useProject';

type View = 'schematic' | 'board' | 'scene';

/** Brings a place in one of the views into sight. */
export type Show = (place: { view: View; sheet?: string; box: Box | null; room: number }) => void;

const VIEWS: { id: View; label: string }[] = [
  { id: 'schematic', label: 'Schematic' },
  { id: 'board', label: 'PCB' },
  { id: 'scene', label: '3D' },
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

/** The same for the board in 3D, which is made only once it is looked at. */
function sceneFreshness({ scene, board }: Project): Freshness | null {
  if (board.status.state === 'absent') return null;
  if (scene.making) return { state: 'updating', label: scene.shown ? 'Updating…' : 'Drawing…' };
  if (scene.failed) return { state: 'stale', label: scene.shown ? 'Out of date' : 'Failed', detail: scene.failed.message };
  if (!scene.shown) return null;
  if (!scene.shown.current) return { state: 'stale', label: 'Out of date' };
  return freshness(board, false);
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

const sectionOf = (view: View, project: Project): Section<unknown> =>
  view === 'schematic' ? project.schematic : project.board;

const ASIDE = { schematic: 'Sheets', board: 'Layers', scene: '3D view' } as const;

const sheetKey = (id: string) => `sheet:${id}`;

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
  const [selection, setSelection] = useState<Selection | null>(null);
  /** Waits here until the view it is for is on screen. */
  const [focus, setFocus] = useState<(Focus & { key: string }) | null>(null);
  const readSchematic = useDetails<SchematicDetails>(schematic.details);
  const readBoard = useDetails<BoardDetails>(board.details);
  const documents = { schematic: readSchematic.details, board: readBoard.details };
  const [showChecks, setShowChecks] = useState(false);
  const [finding, setFinding] = useState<Finding | null>(null);
  const section = sectionOf(view, project);
  const { check } = section;
  const { details: found, current: foundCurrent } = useDetails<{ findings: Finding[] }>(
    check.state === 'done' ? check.findings : null,
  );
  /** The document that the view shows. */
  const kind = view === 'schematic' ? 'schematic' : 'board';
  const net = netOf(selection, documents, kind);

  const sheet = schematic.items.find((s) => s.id === sheetId) ?? schematic.items[0];
  const shown = chosen ?? shownAtFirst(board.items);
  const { status } = section;
  const freshOf = {
    schematic: freshness(schematic, schematic.items.length > 1),
    board: freshness(board, false),
    scene: sceneFreshness(project),
  };
  const fresh = freshOf[view];
  const connection = CONNECTION[project.live.connection];
  const showActivity = connection !== null || project.live.activity.length > 0;

  let key = 'board';
  let label = 'Board';
  let pictures: Picture[] = [];
  let area: ViewBox | null = null;
  if (view === 'schematic' && sheet) {
    key = sheetKey(sheet.id);
    area = sheet.viewBox;
    label = `Sheet ${sheet.name}`;
    if (sheet.asset) pictures = [{ id: sheet.id, src: assetUrl(sheet.asset), label }];
  } else if (view === 'board') {
    area = board.items.find((l) => l.asset)?.viewBox ?? null;
    pictures = bottomFirst(board.items).flatMap((l) =>
      l.asset && shown.has(l.id) ? [{ id: l.id, src: assetUrl(l.asset), label: l.name }] : [],
    );
  }
  const onCamera = useCallback((camera: Camera) => setCameras((all) => ({ ...all, [key]: camera })), [key]);

  const onFocused = useCallback(() => setFocus(null), []);

  const show: Show = ({ view, sheet, box, room }) => {
    setView(view);
    if (sheet) setSheetId(sheet);
    if (box) setFocus({ key: view === 'board' ? 'board' : sheetKey(sheet ?? ''), box, room });
  };
  const picking = {
    selection,
    onPart: (part: Part) => {
      setSelection(selectPart(part));
      show({ view: kind, sheet: view === 'schematic' ? sheet?.id : undefined, box: partBox(part), room: 5 });
    },
    onNet: (name: string) => setSelection({ kind: 'net', name }),
  };
  const held = sheet && documents.schematic?.sheets[sheet.id];
  const onPick = (at: Point, reach: number) => {
    if (view === 'board') {
      if (documents.board) setSelection(pickOnBoard(documents.board, shown, at, reach));
    } else if (documents.schematic && held) {
      setSelection(pickOnSheet(held, documents.schematic.nets, at, reach));
    }
  };
  const findings = showChecks && foundCurrent && check.state === 'done' ? (found?.findings ?? []) : [];
  const onFinding = (picked: Finding) => {
    setFinding(picked);
    const at = boxOf(placesOf(picked));
    const around = kind === 'board' ? 2 : 8;
    const on = view === 'schematic' ? (picked.sheet ?? sheet?.id) : undefined;
    show({ view: kind, sheet: on, box: at && [at[0] - around, at[1] - around, at[2] + around, at[3] + around], room: 4 });
  };
  const netIn = (nets: string[]) => (net === null ? -1 : nets.indexOf(net));
  let overlay = null;
  if (selection && view === 'board' && documents.board) {
    const index = netIn(documents.board.nets);
    overlay = <BoardOverlay board={documents.board} net={index} selection={selection} shown={shown} />;
  } else if (selection && view === 'schematic' && documents.schematic && held) {
    overlay = <SheetOverlay held={held} net={netIn(documents.schematic.nets)} selection={selection} />;
  }

  const here = findings.filter((f) => kind === 'board' || f.sheet === sheet?.id);
  if (here.length > 0) {
    overlay = (
      <>
        {overlay}
        <FindingMarks findings={here} picked={finding} old={check.state === 'done' && !check.current} />
      </>
    );
  }

  const made = view === 'scene' ? project.scene.shown : null;
  const drawn: Status = made ? { state: 'ready', exportMs: made.exportMs } : status;
  let empty: string | null = null;
  if (status.state !== 'ready') empty = describe(status, kind);
  else if (view === 'schematic' && !sheet?.asset) empty = 'KiCad wrote no drawing that is certainly this sheet.';
  else if (pictures.length === 0) empty = 'Choose a layer to show.';

  return (
    <div
      className={showActivity || showProperties || showChecks || selection ? 'app with-side' : 'app'}
      onKeyDown={(e) => {
        if (e.key === 'Escape') setSelection(null);
      }}
    >
      <header>
        <strong className="brand">Tamra</strong>
        <span className="project">{project.name}</span>
        <nav aria-label="Views">
          {VIEWS.map((v) => (
            <button key={v.id} type="button" aria-pressed={view === v.id} onClick={() => setView(v.id)}>
              {v.label}
              {/* The view that is shown has its own label beside the buttons. */}
              {v.id !== view && v.id !== 'scene' && freshOf[v.id] && freshOf[v.id]?.state !== 'saved' && (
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
        <button type="button" className="toggle" aria-pressed={showChecks} onClick={() => setShowChecks(!showChecks)}>
          Checks
        </button>
      </header>

      <aside aria-label={ASIDE[view]}>
        <h2>{ASIDE[view]}</h2>
        {view === 'scene' ? (
          <SceneFacts project={project} />
        ) : view === 'schematic' ? (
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
        {view === 'scene' && board.status.state !== 'absent' ? (
          <BoardScene project={project} />
        ) : empty !== null ? (
          <p className="message" role={status.state === 'failed' ? 'alert' : 'status'}>
            {empty}
          </p>
        ) : (
          <Canvas
            key={key}
            className={net === null ? view : `${view} dimmed`}
            area={area}
            overlay={overlay}
            onPick={onPick}
            focus={focus?.key === key ? focus : null}
            onFocused={onFocused}
            label={label}
            pictures={pictures}
            camera={cameras[key]}
            onCamera={onCamera}
          />
        )}
      </main>

      {(showActivity || showProperties || showChecks || selection) && (
        <div className="side">
          {selection && (
            <Selected
              selection={selection}
              net={net}
              view={kind}
              documents={documents}
              sheets={schematic.items}
              onSelect={setSelection}
              onShow={show}
            />
          )}
          {showChecks && (
            <Checks
              key={kind}
              view={kind}
              check={check}
              ready={project.exporter.state !== 'searching'}
              findings={findings}
              sheets={schematic.items}
              picked={finding}
              onPick={onFinding}
            />
          )}
          {showProperties &&
            (view === 'schematic' ? (
              <SheetProperties read={readSchematic} section={schematic} sheet={sheet} onSheet={setSheetId} {...picking} />
            ) : (
              <BoardProperties read={readBoard} section={board} {...picking} />
            ))}
          {showActivity && <ActivityList live={project.live} onShow={setView} />}
        </div>
      )}

      <footer role="status">
        <span>{error ?? fresh?.detail ?? describe(drawn, kind)}</span>
        {section.snapshot && (
          <span className="number" title="Content hash of the files shown">
            Snapshot {section.snapshot.slice(0, 12)}
          </span>
        )}
      </footer>
    </div>
  );
}
