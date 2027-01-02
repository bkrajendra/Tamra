import { Expand, GripVertical, Maximize2, MessageSquare, Minimize2, Minus, Pin, PinOff, X } from 'lucide-react';
import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react';
import { readCookie, writeCookie } from './cookie';

/** Shrunk to its title, as the user placed it, over the view, or over all of Tamra. */
export type Size = 'min' | 'normal' | 'max' | 'full';

/** Where the chat is while it has its normal size. */
interface Place {
  /** It has a column of its own instead of floating. */
  pinned: boolean;
  /** How wide that column is. */
  column: number;
  width: number;
  height: number;
  /** The corner at the top left. Without one it is at the bottom right of the page. */
  at: { x: number; y: number } | null;
}

const NARROWEST = 300;
const WIDEST = 720;
const LOWEST = 300;
/** As wide as the side panel, so that it leaves the drawing free. */
const PANEL = 320;
/** Keeps the window off the top bar and the status bar. */
const EDGE = { top: 68, side: 8, bottom: 62 };
/** So far the pointer moves before it drags. */
const DRAG = 5;
/** So long it stays where it is before that is remembered. */
const SAVE_MS = 200;

const between = (least: number, value: number, most: number) => Math.round(Math.max(least, Math.min(value, most)));
const inColumn = (width: number) => between(NARROWEST, width, WIDEST);

const COLUMN_COOKIE = 'tamra_chat';
const WINDOW_COOKIE = 'tamra_chat_window';

function savedPlace(): Place {
  const [how, ...rest] = readCookie(WINDOW_COOKIE)?.split('_') ?? [];
  const [width = PANEL, height = 600, x, y] = rest.map(Number).filter(Number.isFinite);
  return {
    pinned: how === 'pinned',
    column: inColumn(Number(readCookie(COLUMN_COOKIE)) || 380),
    width: Math.max(NARROWEST, width),
    height: Math.max(LOWEST, height),
    at: x === undefined || y === undefined ? null : { x, y },
  };
}

function savePlace({ pinned, column, width, height, at }: Place) {
  writeCookie(COLUMN_COOKIE, String(column));
  writeCookie(WINDOW_COOKIE, [pinned ? 'pinned' : 'floats', width, height, ...(at ? [at.x, at.y] : [])].join('_'));
}

export interface Placed {
  place: Place;
  size: Size;
  move: (change: Partial<Place>) => void;
  resize: (size: Size) => void;
}

export function useChatWindow(): Placed {
  const [place, setPlace] = useState(savedPlace);
  const [size, resize] = useState<Size>('normal');
  const saved = useRef(place);
  // Not at each step while it is dragged.
  useEffect(() => {
    if (place === saved.current) return;
    const timer = window.setTimeout(() => {
      saved.current = place;
      savePlace(place);
    }, SAVE_MS);
    return () => window.clearTimeout(timer);
  }, [place]);
  const move = (change: Partial<Place>) => setPlace({ ...place, ...change });
  return { place, size, move, resize };
}

/** The same window, kept between the two bars. */
function inside(at: { x: number; y: number }, width: number, height: number) {
  return {
    x: between(EDGE.side, at.x, window.innerWidth - width - EDGE.side),
    y: between(EDGE.top, at.y, window.innerHeight - height - EDGE.bottom),
  };
}

const SIDES = ['n', 'w', 'nw', 'e', 's', 'ne', 'sw', 'se'] as const;
/** In the corner of the page only these can be moved. */
const SIDES_IN_CORNER = SIDES.slice(0, 3);

interface Props {
  placed: Placed;
  /** What the assistant does, which also a shrunk window tells. */
  state: 'works' | 'waits' | null;
  onClose: () => void;
  children: ReactNode;
}

/**
 * The frame of the chat: a window that floats over the view, or a column beside it.
 * What is inside stays the same in all sizes, so nothing that was typed is lost.
 */
export function ChatWindow({ placed, state, onClose, children }: Props) {
  const { place, size, move, resize } = placed;
  const frame = useRef<HTMLElement>(null);
  const from = useRef<{ x: number; y: number; box: DOMRect; drags: boolean }>(null);
  /** When it came back from its title, as a double click must not go on to the next size. */
  const back = useRef(0);
  const floats = !place.pinned && size === 'normal';

  const grab = (e: PointerEvent<HTMLElement>) => {
    if (e.button !== 0 || !frame.current) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    from.current = { x: e.clientX, y: e.clientY, box: frame.current.getBoundingClientRect(), drags: false };
  };
  const release = () => (from.current = null);

  const drag = (e: PointerEvent) => {
    const start = from.current;
    if (!start) return;
    const [dx, dy] = [e.clientX - start.x, e.clientY - start.y];
    if (!start.drags && Math.hypot(dx, dy) < DRAG) return;
    start.drags = true;
    const { box } = start;
    if (!place.pinned) return move({ at: inside({ x: box.x + dx, y: box.y + dy }, box.width, box.height) });
    // Out of its column, the window hangs on the pointer.
    const height = Math.min(place.height, window.innerHeight - EDGE.top - EDGE.bottom);
    const at = inside({ x: e.clientX - place.width / 2, y: e.clientY - 20 }, place.width, height);
    from.current = { x: e.clientX, y: e.clientY, box: new DOMRect(at.x, at.y, place.width, height), drags: true };
    move({ pinned: false, at });
  };

  const stretch = (side: string, box: DOMRect, dx: number, dy: number) => {
    const west = side.includes('w');
    const north = side.includes('n');
    const width = west
      ? between(NARROWEST, box.width - dx, box.right - EDGE.side)
      : between(NARROWEST, box.width + (side.includes('e') ? dx : 0), window.innerWidth - box.x - EDGE.side);
    const height = north
      ? between(LOWEST, box.height - dy, box.bottom - EDGE.top)
      : between(LOWEST, box.height + (side.includes('s') ? dy : 0), window.innerHeight - box.y - EDGE.bottom);
    const at = place.at && inside({ x: west ? box.right - width : box.x, y: north ? box.bottom - height : box.y }, width, height);
    move({ width, height, at });
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const step = { ArrowLeft: [-20, 0], ArrowRight: [20, 0], ArrowUp: [0, -20], ArrowDown: [0, 20] }[e.key];
    const box = frame.current?.getBoundingClientRect();
    if (!step || !box) return;
    e.preventDefault();
    const [dx = 0, dy = 0] = step;
    if (!e.shiftKey) move({ at: inside({ x: box.x + dx, y: box.y + dy }, box.width, box.height) });
    // It grows to where there is room: up and to the left in the corner of the page.
    else if (place.at) stretch('se', box, dx, dy);
    else stretch('nw', box, dx, dy);
  };

  const restore = () => {
    back.current = Date.now();
    resize('normal');
  };
  const control = (label: string, Icon: typeof X, run: () => void, pressed?: boolean) => (
    <button type="button" className="icon" aria-label={label} title={label} aria-pressed={pressed} onClick={run}>
      <Icon size={15} aria-hidden="true" />
    </button>
  );
  const large = size === 'max' || size === 'full';

  return (
    <section
      ref={frame}
      className="card chat"
      aria-label="Chat"
      data-size={size}
      data-place={place.pinned ? 'pinned' : place.at ? 'free' : 'corner'}
      style={
        {
          '--width': `${place.width}px`,
          '--height': `${place.height}px`,
          '--x': `${place.at?.x}px`,
          '--y': `${place.at?.y}px`,
        } as CSSProperties
      }
    >
      {place.pinned && size === 'normal' && <Edge width={place.column} onWidth={(column) => move({ column: inColumn(column) })} />}
      {floats &&
        (place.at ? SIDES : SIDES_IN_CORNER).map((side) => (
          <div
            key={side}
            className="side"
            data-side={side}
            onPointerDown={grab}
            onPointerMove={(e) => from.current && stretch(side, from.current.box, e.clientX - from.current.x, e.clientY - from.current.y)}
            onPointerUp={release}
            onPointerCancel={release}
          />
        ))}
      <div
        className="title"
        data-state={state}
        onPointerDown={(e) => {
          const on = (e.target as Element).closest('button');
          if (size === 'normal' && (!on || on.classList.contains('grab'))) grab(e);
        }}
        onPointerMove={drag}
        onPointerUp={release}
        onPointerCancel={release}
        onDoubleClick={(e) => {
          if ((e.target as Element).closest('button') || Date.now() - back.current < 600) return;
          resize(size === 'normal' ? 'max' : 'normal');
        }}
      >
        {floats && (
          <button
            type="button"
            className="grab"
            aria-label="Move the chat with the arrow keys, or change its size with Shift and the arrow keys"
            title="Drag to move. Arrow keys move it too, and with Shift they change its size."
            onKeyDown={onKeyDown}
          >
            <GripVertical size={14} aria-hidden="true" />
          </button>
        )}
        {size === 'min' ? (
          <button type="button" className="name" title="Open the chat" onClick={restore}>
            <MessageSquare size={14} aria-hidden="true" />
            <strong>Chat</strong>
            <span role="status">{state === 'waits' ? 'Waiting for you' : state === 'works' ? 'Working…' : ''}</span>
          </button>
        ) : (
          <strong className="name">Chat</strong>
        )}
        {size !== 'min' &&
          control(
            place.pinned ? 'Let it float' : 'Pin to the side',
            place.pinned ? PinOff : Pin,
            () => {
              move({ pinned: !place.pinned });
              resize('normal');
            },
          )}
        {size === 'min' ? control('Restore', Maximize2, restore) : control('Minimise', Minus, () => resize('min'))}
        {size !== 'min' && control(large ? 'Restore' : 'Maximise', large ? Minimize2 : Maximize2, () => resize(large ? 'normal' : 'max'))}
        {size !== 'min' && size !== 'full' && control('Full screen', Expand, () => resize('full'))}
        {control('Hide the chat', X, onClose)}
      </div>
      <div className="chat-body">{children}</div>
    </section>
  );
}

/** The left edge of the column, which can be moved. */
function Edge({ width, onWidth }: { width: number; onWidth: (width: number) => void }) {
  const from = useRef<{ x: number; width: number }>(null);
  return (
    <div
      className="edge"
      role="separator"
      tabIndex={0}
      aria-label="Width of the chat"
      aria-orientation="vertical"
      aria-valuenow={width}
      aria-valuemin={NARROWEST}
      aria-valuemax={WIDEST}
      onPointerDown={(e: PointerEvent<HTMLDivElement>) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        from.current = { x: e.clientX, width };
      }}
      onPointerMove={(e) => from.current && onWidth(from.current.width + from.current.x - e.clientX)}
      onPointerUp={() => (from.current = null)}
      onPointerCancel={() => (from.current = null)}
      onKeyDown={(e) => {
        const step = { ArrowLeft: 20, ArrowRight: -20 }[e.key];
        if (step) onWidth(width + step);
      }}
    />
  );
}
