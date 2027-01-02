import { Box as BoxIcon, CircleAlert, CircleCheck, CircleDashed, Cpu, File, Search, Spline, X } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import type { AgentStatus, ReviewPlace } from './agent';
import type { Projects } from './App';
import { ActivityList } from './ActivityList';
import { ofFinding, ofReview, ofSelection, ofSheet, type Attachment } from './attach';
import {
  assetUrl,
  runCheck,
  type BoardDetails,
  type Finding,
  type Flow,
  type Part,
  type Point,
  type Project,
  type SchematicDetails,
  type Section,
  type Status,
  type Tools,
  type ViewBox,
} from './api';
import { BoardScene } from './BoardScene';
import { Canvas, type Camera, type Focus, type Picture } from './Canvas';
import { Chat } from './Chat';
import { useChatWindow } from './ChatWindow';
import { Checks, FindingMarks, placesOf, verdict } from './Checks';
import { savedFollows, savedFrame, savedToolsShown, saveFollows, saveFrame, saveToolsShown, type Controls, type Tool } from './controls';
import { mm } from './facts';
import { boxOf, type Box } from './geometry';
import { Header } from './Header';
import { Shortcuts } from './Help';
import { Layers } from './LayerList';
import { bottomFirst, shownAtFirst } from './layers';
import { backgroundFor, savedLook, saveLook, type Look } from './look';
import { menusOf } from './menus';
import { BoardOverlay, SheetOverlay } from './Overlay';
import { PageWindow } from './PageWindow';
import { BoardProperties, FIND_PART, SceneProperties, SheetProperties } from './Properties';
import { RenderQuestion } from './RenderQuestion';
import { ReviewCard, StartReview } from './Review';
import { SceneSettings } from './SceneSettings';
import { Selected } from './Selected';
import { netOf, partBox, pickOnBoard, pickOnSheet, selectPart, spotOf, type Selection } from './selection';
import { ancestors, Sheets } from './SheetList';
import { StatusBar } from './StatusBar';
import { TabStrip } from './TabStrip';
import { useAppearance, useDark } from './theme';
import { LookMenu, Toolbar, ZoomBar } from './Toolbar';
import { useDetails } from './useDetails';
import { usePages } from './usePages';
import { useRecheck } from './useRecheck';

export type View = 'schematic' | 'board' | 'scene';

/** Brings a place in one of the views into sight. */
export type Show = (place: { view: View; sheet?: string; box: Box | null; room: number }) => void;

export const VIEWS = [
  { id: 'schematic', label: 'Schematic', Icon: Spline },
  { id: 'board', label: 'PCB', Icon: Cpu },
  { id: 'scene', label: '3D', Icon: BoxIcon },
] as const;

const TABS = [
  { id: 'details', label: 'Details' },
  { id: 'checks', label: 'Checks' },
  { id: 'activity', label: 'Activity' },
] as const;
type Tab = (typeof TABS)[number]['id'];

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

export interface Freshness {
  state: 'saved' | 'unsaved' | 'updating' | 'stale';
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

const sectionOf = (view: View, project: Project): Section<unknown> =>
  view === 'schematic' ? project.schematic : project.board;

const LEFT = { schematic: 'Sheets', board: 'Layers', scene: '3D view' } as const;

const DEMOS = 'https://gitlab.com/kicad/code/kicad/-/tree/master/demos/pic_programmer';

const sheetKey = (id: string) => `sheet:${id}`;

const wide = (px: number) => window.matchMedia(`(min-width: ${px}px)`).matches;

/** Below this width, the side panel and the chat take turns. */
const ROOM_FOR_BOTH = 1400;

const isTyping = (target: EventTarget | null) =>
  target instanceof HTMLElement && target.closest('input:not([type=checkbox], [type=range]), textarea, dialog') !== null;

interface Props {
  project: Project;
  flow?: Flow;
  path: string;
  /** It is the board that comes with Tamra. */
  sample?: boolean;
  tools: Tools;
  onAbout: () => void;
  /** Tamra's own, for the status bar. */
  version: ReactNode;
  error: string | null;
  projects: Projects;
  /** Whether the user wants the chat. */
  chat?: boolean;
  agent?: AgentStatus | null;
  /** The review that runs beside it. */
  review?: AgentStatus | null;
  /** What the chat asks at once, for a project that was just made. */
  begin?: string | null;
  onBegun?: () => void;
}

export function Workspace({
  project,
  flow,
  path,
  sample = false,
  tools,
  onAbout,
  version,
  error,
  projects,
  chat = false,
  agent = null,
  review = null,
  begin = null,
  onBegun,
}: Props) {
  const { schematic, board } = project;
  const [view, setView] = useState<View>(schematic.status.state === 'absent' ? 'board' : 'schematic');
  const [sheetId, setSheetId] = useState<string | null>(null);
  /** The sheets that have a tab, in the order they were opened. */
  const [visited, setVisited] = useState<string[]>([]);
  // Until the person changes a layer, the choice follows what KiCad has drawn.
  const [chosen, setChosen] = useState<Set<string> | null>(null);
  const [showLeft, setShowLeft] = useState(() => wide(701));
  const [showChat, setShowChat] = useState(false);
  const placed = useChatWindow();
  const chatting = chat && showChat;
  /** It takes a column, instead of floating over the others. */
  const beside = chatting && placed.place.pinned && placed.size === 'normal';
  useEffect(() => {
    if (begin !== null) setShowChat(true);
  }, [begin]);
  const [showRight, setShowRight] = useState(() => wide(1001));
  useEffect(() => {
    if (!beside) return;
    const room = window.matchMedia(`(min-width: ${ROOM_FOR_BOTH}px)`);
    const fit = () => {
      if (!room.matches) setShowRight(false);
    };
    fit();
    room.addEventListener('change', fit);
    return () => room.removeEventListener('change', fit);
  }, [beside]);
  useRecheck(project, agent !== null && agent.state !== 'ready' && agent.state !== 'ended');
  const [tab, setTab] = useState<Tab>('details');
  const [filter, setFilter] = useState<string | null>(null);
  const [tool, setTool] = useState<Tool>('select');
  const [toolsShown, setToolsShown] = useState(savedToolsShown);
  const [follows, setFollows] = useState(savedFollows);
  const [grid, setGrid] = useState(true);
  const [frame, setFrame] = useState(savedFrame);
  const showFrame = (shown: boolean) => {
    saveFrame(shown);
    setFrame(shown);
  };
  /** The window with page settings that is open: the project's, or those of a sheet file. */
  const [paging, setPaging] = useState<{ file: string | null } | null>(null);
  const canPage = !sample && schematic.status.state !== 'absent';
  const pages = usePages(canPage ? schematic.snapshot : null);
  const [look, setLook] = useState(savedLook);
  const changeLook = (next: Look) => {
    saveLook(next);
    setLook(next);
  };
  const [askLater, setAskLater] = useState(false);
  const { theme, sheets } = useAppearance();
  const dark = useDark();
  const background = look.background ?? backgroundFor(dark);
  const [help, setHelp] = useState(false);
  /** The window in which a review is started. */
  const [starting, setStarting] = useState(false);
  /** On its way into the chat. */
  const [handed, setHanded] = useState<Attachment | null>(null);
  const [cameras, setCameras] = useState<Record<string, Camera>>({});
  const [selection, setSelection] = useState<Selection | null>(null);
  /** Waits here until the view it is for is on screen. */
  const [focus, setFocus] = useState<(Focus & { key: string }) | null>(null);
  const [finding, setFinding] = useState<Finding | null>(null);
  const controls = useRef<Controls>(null);
  const drawing = useRef<HTMLElement>(null);
  const readSchematic = useDetails<SchematicDetails>(schematic.details);
  const readBoard = useDetails<BoardDetails>(board.details);
  const documents = { schematic: readSchematic.details, board: readBoard.details };
  const finish = readBoard.details?.finish ?? null;
  const seen = useMemo(() => ({ ...look, background, finish }), [look, background, finish]);
  const section = sectionOf(view, project);
  const { check, status } = section;
  const { details: found, current: foundCurrent } = useDetails<{ findings: Finding[] }>(
    check.state === 'done' ? check.findings : null,
  );
  /** The document that the view shows. */
  const kind = view === 'schematic' ? 'schematic' : 'board';
  const net = netOf(selection, documents, kind);

  const sheet = schematic.items.find((s) => s.id === sheetId) ?? schematic.items[0];
  const tabs = schematic.items.length === 0 ? [] : tabsOf(visited, sheet, schematic.items);
  const shown = chosen ?? shownAtFirst(board.items);
  const freshOf = {
    schematic: freshness(schematic, schematic.items.length > 1),
    board: freshness(board, false),
    scene: sceneFreshness(project),
  };
  const fresh = freshOf[view];

  let key = 'board';
  let label = 'Board';
  let pictures: Picture[] = [];
  let area: ViewBox | null = null;
  if (view === 'schematic' && sheet) {
    key = sheetKey(sheet.id);
    area = sheet.viewBox;
    label = `Sheet ${sheet.name}`;
    const drawing = (frame && sheet.framed) || sheet.asset;
    if (drawing) pictures = [{ id: sheet.id, src: assetUrl(drawing), label }];
  } else if (view === 'board') {
    area = board.items.find((l) => l.asset)?.viewBox ?? null;
    pictures = bottomFirst(board.items).flatMap((l) =>
      l.asset && shown.has(l.id) ? [{ id: l.id, src: assetUrl(l.asset), label: l.name }] : [],
    );
  }
  const onCamera = useCallback((camera: Camera) => setCameras((all) => ({ ...all, [key]: camera })), [key]);
  const onFocused = useCallback(() => setFocus(null), []);

  const goToSheet = (id: string) => {
    // The one on screen keeps its tab, also when it was not opened by hand.
    setVisited([...new Set([...tabs.map((s) => s.id), id])]);
    setSheetId(id);
  };
  const closeTab = (id: string) => {
    const at = tabs.findIndex((s) => s.id === id);
    const left = tabs.filter((s) => s.id !== id);
    setVisited(left.map((s) => s.id));
    if (id === sheet?.id) setSheetId((left[at] ?? left[at - 1])?.id ?? null);
  };
  const follow = (next: boolean) => {
    saveFollows(next);
    setFollows(next);
  };
  const goToView = (next: View) => {
    setView(next);
    setFilter(null);
  };
  const select = (next: Selection | null) => {
    setSelection(next);
    if (next) setTab('details');
  };
  const show: Show = ({ view, sheet, box, room }) => {
    goToView(view);
    if (sheet) goToSheet(sheet);
    if (box) setFocus({ key: view === 'board' ? 'board' : sheetKey(sheet ?? ''), box, room });
  };
  const picking = {
    selection,
    onPart: (part: Part) => {
      select(selectPart(part));
      // In 3D there is no place to go to, so the view stays.
      if (view !== 'scene') {
        show({ view: kind, sheet: view === 'schematic' ? sheet?.id : undefined, box: partBox(part), room: 5 });
      }
    },
    onNet: (name: string) => select({ kind: 'net', name }),
  };
  const held = sheet && documents.schematic?.sheets[sheet.id];
  const pick = (at: Point, reach: number): Selection | null => {
    if (view === 'board') return documents.board && pickOnBoard(documents.board, shown, at, reach);
    return documents.schematic && held ? pickOnSheet(held, documents.schematic.nets, at, reach) : null;
  };
  const onPick = (at: Point, reach: number) => {
    if (documents[kind]) select(pick(at, reach));
  };
  const showChecks = showRight && tab === 'checks';
  const findings = showChecks && foundCurrent && check.state === 'done' ? (found?.findings ?? []) : [];
  const onFinding = (picked: Finding) => {
    setFinding(picked);
    const at = boxOf(placesOf(picked));
    const around = kind === 'board' ? 2 : 8;
    const on = view === 'schematic' ? (picked.sheet ?? sheet?.id) : undefined;
    show({ view: kind, sheet: on, box: at && [at[0] - around, at[1] - around, at[2] + around, at[3] + around], room: 4 });
  };
  const onReviewed = (places: ReviewPlace[]) => {
    const spot = spotOf(places, documents, kind);
    if (!spot) return;
    setSelection(spot.selection);
    show({ ...spot, room: 5 });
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

  let empty: string | null = null;
  if (status.state !== 'ready') empty = describe(status, kind);
  else if (view === 'schematic' && !sheet?.asset) empty = 'KiCad wrote no drawing that is certainly this sheet.';
  else if (view === 'board' && pictures.length === 0) empty = 'Choose a layer to show.';
  const onScreen = view === 'scene' ? project.scene.shown !== null : empty === null;

  const openRight = (shown: boolean) => {
    setShowRight(shown);
    if (!shown) return;
    if (beside && !wide(ROOM_FOR_BOTH)) setShowChat(false);
    if (placed.size === 'full') placed.resize('normal');
  };
  const openChat = (shown: boolean) => {
    setShowChat(shown);
    // One that was hidden comes back in its usual size.
    if (!showChat || placed.size === 'min') placed.resize('normal');
  };
  const openTab = (next: Tab) => {
    openRight(true);
    setTab(next);
  };
  useEffect(() => {
    if (review?.state === 'waiting') openTab('checks');
  }, [review?.state]);
  /** The panel opens beside the drawing, which must not hide what was clicked. */
  const onOpen = (at: Point, reach: number) => {
    if (!pick(at, reach)) return;
    openTab('details');
    setFocus({ key, box: [...at, ...at], room: null });
  };
  const findPart = () => {
    openTab('details');
    // The box may only be on screen after the next render.
    requestAnimationFrame(() => document.getElementById(FIND_PART)?.focus());
  };
  const fullScreen = () => {
    if (document.fullscreenElement) void document.exitFullscreen();
    else void drawing.current?.requestFullscreen().catch(() => {});
  };
  const savePicture = async () => {
    const picture = await controls.current?.picture?.();
    if (!picture) return;
    const link = document.createElement('a');
    link.href = URL.createObjectURL(picture);
    link.download = `${project.name}-3d.png`;
    link.click();
    URL.revokeObjectURL(link.href);
  };
  const startCheck = (document: 'schematic' | 'board') => {
    if (kind !== document) goToView(document);
    openTab('checks');
    // How it goes, and that it failed, comes with the project.
    void runCheck(document).catch(() => {});
  };

  // The latest of them, for a listener that stays.
  const keys = useRef<(e: KeyboardEvent) => void>(null);
  useEffect(() => {
    keys.current = (e) => {
      if (document.querySelector('dialog[open]')) return;
      if (chatting && placed.size === 'full' && e.key === 'Escape' && !e.isComposing) {
        placed.resize('normal');
        return;
      }
      const command = e.ctrlKey || e.metaKey;
      if (command && !e.altKey && !e.shiftKey) {
        const action = { o: projects.choose, k: findPart, b: () => setShowLeft(!showLeft) }[e.key.toLowerCase()];
        if (!action) return;
        e.preventDefault();
        action();
      } else if (!e.altKey && !command && !isTyping(e.target)) {
        const next = VIEWS[Number(e.key) - 1];
        if (next) goToView(next.id);
        else if (e.key === 'v') setTool('select');
        else if (e.key === 'h') setTool('pan');
        else if (e.key === 'Escape') setSelection(null);
      }
    };
  });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => keys.current?.(e);
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const ready = project.exporter.state === 'available';
  const menus = menusOf({
    projects,
    path,
    view,
    onView: goToView,
    controls,
    onScreen,
    left: { name: LEFT[view], shown: showLeft, set: setShowLeft },
    right: { shown: showRight, set: openRight },
    tools: {
      shown: toolsShown,
      set: (next) => {
        saveToolsShown(next);
        setToolsShown(next);
      },
    },
    grid: { shown: grid, set: setGrid },
    frame: { shown: frame, set: showFrame },
    onProjectSettings: canPage ? () => setPaging({ file: null }) : null,
    follow: chat ? { shown: follows, set: follow } : null,
    fullScreen,
    theme,
    checks: {
      schematic: ready && schematic.status.state !== 'absent' && schematic.check.state !== 'running',
      board: ready && board.status.state !== 'absent' && board.check.state !== 'running',
      run: startCheck,
      show: () => openTab('checks'),
      review: chat && review === null ? () => setStarting(true) : null,
    },
    findPart,
    clear: selection ? () => setSelection(null) : null,
    onHelp: () => setHelp(true),
    onAbout,
  });

  const name = kind === 'board' ? 'DRC' : 'ERC';
  const offers = [
    selection && ofSelection(selection, net, documents, schematic.items),
    finding && findings.includes(finding) && ofFinding(finding, name, schematic.items),
    view === 'schematic' && schematic.items.length > 1 && sheet && ofSheet(sheet),
  ].filter((offer) => !!offer);
  const { good, text: checked } = verdict(check, name);
  const CheckIcon = good === null ? CircleDashed : good ? CircleCheck : CircleAlert;
  const checkIcon = <CheckIcon size={16} className="verdict" data-good={good} aria-hidden="true" />;
  const details = documents.board;
  const facts =
    kind === 'schematic'
      ? [held?.paper]
      : [
          details && `${details.copperLayers} layers`,
          details?.sizeMm && `${mm(details.sizeMm[0])} × ${mm(details.sizeMm[1])} mm`,
          details?.thicknessMm && `${mm(details.thicknessMm)} mm thick`,
        ];

  return (
    <div
      className={['app', showLeft && 'with-left', showRight && 'with-right', beside && 'with-chat'].filter(Boolean).join(' ')}
      style={{ '--chat': `${placed.place.column}px`, '--chat-width': `${placed.place.width}px` } as CSSProperties}
    >
      <Header
        project={project}
        menus={menus}
        onMenus={projects.refresh}
        view={view}
        freshOf={freshOf}
        showLeft={showLeft}
        onLeft={() => setShowLeft(!showLeft)}
        showRight={showRight}
        onRight={() => openRight(!showRight)}
        onView={goToView}
        onFind={findPart}
        onActivity={() => openTab('activity')}
        chat={chat ? { shown: chatting && placed.size !== 'min', waits: agent?.state === 'waiting', set: openChat } : null}
        onHelp={() => setHelp(true)}
      />

      {showLeft && (
        <aside className="card left" aria-label={LEFT[view]}>
          <div className="heading">
            <h2>{LEFT[view]}</h2>
            {view !== 'scene' && (
              <button
                type="button"
                className="icon"
                aria-label={`Search the ${LEFT[view].toLowerCase()}`}
                title="Search"
                aria-pressed={filter !== null}
                onClick={() => setFilter(filter === null ? '' : null)}
              >
                <Search size={18} aria-hidden="true" />
              </button>
            )}
          </div>
          {filter !== null && view !== 'scene' && (
            <input
              type="search"
              className="field filter"
              autoFocus
              placeholder="Name"
              aria-label={`Find in the ${LEFT[view].toLowerCase()}`}
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
            />
          )}
          {view === 'scene' ? (
            <SceneSettings look={look} background={background} onLook={changeLook} onReset={() => controls.current?.fit()} />
          ) : view === 'schematic' ? (
            <div className="scroll">
              <Sheets project={project.name} sheets={schematic.items} current={sheet} filter={filter ?? ''} onSheet={goToSheet} />
            </div>
          ) : (
            <Layers
              layers={board.items}
              shown={shown}
              drawn={status.state === 'ready'}
              filter={filter ?? ''}
              onShown={setChosen}
            />
          )}
        </aside>
      )}

      <div className="center">
        <main ref={drawing} className="card">
          <div className="tabs">
            <TabStrip current={view === 'schematic' ? (sheet?.id ?? '') : view}>
              {view === 'schematic' ? (
                tabs.map((s, i) => (
                  // Each tab lies over the one after it, and the current one over all.
                  <span
                    key={s.id}
                    className="tab"
                    data-current={s.id === sheet?.id}
                    style={{ zIndex: s.id === sheet?.id ? tabs.length + 1 : tabs.length - i }}
                  >
                    <button
                      type="button"
                      className="name"
                      title={s.depth === 0 && path ? path : [...ancestors(schematic.items, s), s].map((on) => on.name).join(' / ')}
                      aria-current={s.id === sheet?.id ? 'page' : undefined}
                      onClick={() => setSheetId(s.id)}
                    >
                      <File size={16} aria-hidden="true" />
                      {s.name}
                      {s.depth === 0 && <TabView name="Schematic" />}
                    </button>
                    {s.id !== schematic.items[0]?.id && (
                      <button type="button" className="close" aria-label={`Close ${s.name}`} onClick={() => closeTab(s.id)}>
                        <X size={14} aria-hidden="true" />
                      </button>
                    )}
                  </span>
                ))
              ) : (
                <span className="tab" data-current>
                  <span className="name" title={path || undefined}>
                    {view === 'board' ? <Cpu size={16} aria-hidden="true" /> : <BoxIcon size={16} aria-hidden="true" />}
                    {project.name}
                    <TabView name={view === 'board' ? 'PCB' : '3D'} />
                  </span>
                </span>
              )}
            </TabStrip>
            {sample && (
              <span className="fresh">
                Sample from{' '}
                <a href={DEMOS} target="_blank" rel="noopener noreferrer">
                  KiCad’s demos
                </a>
                , CC BY-SA 4.0
              </span>
            )}
            {fresh && !sample && (
              <span
                className="fresh"
                data-state={fresh.state}
                role="status"
                title={[fresh.detail, section.snapshot && `Snapshot ${section.snapshot.slice(0, 12)}`].filter(Boolean).join('\n')}
              >
                {fresh.label}
              </span>
            )}
          </div>
          <div className="stage-area">
            {view === 'scene' && board.status.state !== 'absent' ? (
              <BoardScene project={project} look={seen} tool={tool} controls={controls} />
            ) : empty !== null ? (
              <p className="message" role={status.state === 'failed' ? 'alert' : 'status'}>
                {empty}
              </p>
            ) : (
              <Canvas
                key={key}
                className={[view, net !== null && 'dimmed', dark && sheets === 'follow' && 'night'].filter(Boolean).join(' ')}
                area={area}
                overlay={overlay}
                onPick={onPick}
                onOpen={onOpen}
                focus={focus?.key === key ? focus : null}
                onFocused={onFocused}
                label={label}
                pictures={pictures}
                camera={cameras[key]}
                onCamera={onCamera}
                tool={tool}
                grid={grid && view === 'schematic'}
                controls={controls}
              />
            )}
            {toolsShown && (
              <Toolbar
                view={view}
                controls={controls}
                ready={onScreen}
                tool={tool}
                onTool={setTool}
                grid={grid}
                onGrid={setGrid}
                left={showLeft}
                onLeft={setShowLeft}
                onPicture={() => void savePicture()}
              />
            )}
            {view === 'scene' && onScreen && <LookMenu look={look} onLook={changeLook} />}
            {onScreen && (
              <ZoomBar
                controls={controls}
                percent={view === 'scene' ? null : Math.round((cameras[key]?.scale ?? 1) * 100)}
                onFullScreen={fullScreen}
              />
            )}
          </div>
        </main>
      </div>

      {showRight && (
        <div className="right">
          <div className="card panel-tabs" role="tablist" aria-label="Side panel">
            {TABS.map(({ id, label }) => (
              <button
                key={id}
                type="button"
                role="tab"
                id={`tab-${id}`}
                aria-selected={tab === id}
                aria-controls="side-panel"
                onClick={() => setTab(id)}
              >
                {id === 'checks' && checkIcon}
                {label}
              </button>
            ))}
          </div>
          <div id="side-panel" className="cards" role="tabpanel" aria-labelledby={`tab-${tab}`}>
            {tab === 'details' && (
              <>
                {selection && (
                  <Selected
                    selection={selection}
                    net={net}
                    view={kind}
                    documents={documents}
                    sheets={schematic.items}
                    onSelect={select}
                    onShow={show}
                  />
                )}
                {view === 'schematic' ? (
                  <SheetProperties
                    read={readSchematic}
                    section={schematic}
                    sheet={sheet}
                    onSheet={goToSheet}
                    page={(sheet && pages.read?.sheets[sheet.file]) ?? null}
                    onPage={(file) => setPaging({ file })}
                    {...picking}
                  />
                ) : (
                  <BoardProperties read={readBoard} section={board} {...picking}>
                    {view === 'scene' && <SceneProperties project={project} />}
                  </BoardProperties>
                )}
              </>
            )}
            {tab === 'checks' && (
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
            {tab === 'checks' && chat && (
              <ReviewCard
                status={review}
                design={`${schematic.snapshot} ${board.snapshot}`}
                onStart={() => setStarting(true)}
                onGo={onReviewed}
                onFix={(finding) => {
                  setHanded(ofReview(finding));
                  openChat(true);
                }}
              />
            )}
            {tab === 'activity' && <ActivityList live={project.live} onShow={goToView} />}
          </div>
        </div>
      )}

      {chatting && (
        <Chat
          status={agent}
          tools={tools}
          flow={flow}
          offers={offers}
          view={kind}
          onView={goToView}
          follows={follows}
          onFollows={follow}
          placed={placed}
          onSettings={projects.settings}
          onClose={() => openChat(false)}
          begin={begin}
          onBegun={onBegun}
          handed={handed}
          onTaken={() => setHanded(null)}
          onReview={() => setStarting(true)}
        />
      )}

      <StatusBar
        problem={error ?? fresh?.detail ?? null}
        check={
          <button type="button" onClick={() => openTab('checks')}>
            {checkIcon}
            {checked}
          </button>
        }
        tools={tools}
        onTools={projects.settings}
        facts={facts.filter((f): f is string => Boolean(f))}
        showsPointer={view !== 'scene'}
        version={version}
      />
      {view === 'scene' && board.status.state !== 'absent' && look.quality === null && !askLater && (
        <RenderQuestion onChoose={(quality) => changeLook({ ...look, quality })} onClose={() => setAskLater(true)} />
      )}
      {paging && (
        <PageWindow
          file={paging.file}
          sheets={schematic.items}
          onClose={() => setPaging(null)}
          onSaved={(paged) => {
            setPaging(null);
            if (!paged) return;
            showFrame(true);
            pages.again();
          }}
        />
      )}
      {starting && (
        <StartReview
          onClose={() => setStarting(false)}
          onStarted={() => {
            setStarting(false);
            openTab('checks');
          }}
        />
      )}
      {help && <Shortcuts onClose={() => setHelp(false)} />}
    </div>
  );
}

/** The view's name, after the project's on a tab. */
function TabView({ name }: { name: string }) {
  return (
    <>
      <span className="bar">|</span>
      {name}
    </>
  );
}

/** The sheets with a tab: always the first sheet, then those visited that are still there and the one on screen. */
function tabsOf<T extends { id: string }>(visited: string[], current: T | undefined, sheets: T[]): T[] {
  const open = visited.flatMap((id) => sheets.find((s) => s.id === id) ?? []);
  return [...new Set([...sheets.slice(0, 1), ...open, ...(current ? [current] : [])])];
}
