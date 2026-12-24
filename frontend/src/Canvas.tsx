import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import type { Point, ViewBox } from './api';
import type { Box } from './geometry';

export interface Camera {
  /** Screen position of the drawing's top left corner. */
  x: number;
  y: number;
  scale: number;
  /** Set while the view is as Fit left it, so that it can follow the window's size. */
  fitted?: boolean;
}

export interface Picture {
  id: string;
  src: string;
  label: string;
}

/** A part of the drawing to bring into view. */
export interface Focus {
  box: Box;
  /** How many times larger than the box the view should be. */
  room: number;
}

interface Props {
  /** Drawn in order, the last on top. All must cover the same area. */
  pictures: Picture[];
  label: string;
  className: string;
  /** What the pictures cover. Without it nothing can be picked. */
  area: ViewBox | null;
  /** Shapes over the pictures, in the units of `area`. */
  overlay: ReactNode;
  /** Called with a place in the units of `area`, and how far from it a click may miss. */
  onPick: (at: Point, reach: number) => void;
  focus: Focus | null;
  onFocused: () => void;
  /** Where the view was left, if it was shown before. */
  camera: Camera | undefined;
  onCamera: (camera: Camera) => void;
}

interface Size {
  width: number;
  height: number;
}

const MARGIN = 24;
const MIN_SCALE = 0.05;
const MAX_SCALE = 60;
const KEY_PAN = 60;
const PX_PER_MM = 96 / 25.4;
/** Movements smaller than this are still a click. */
const CLICK_PX = 4;
const REACH_PX = 5;

const clamp = (scale: number) => Math.min(MAX_SCALE, Math.max(MIN_SCALE, scale));

interface DrawingProps {
  picture: Picture;
  style: CSSProperties;
  onSize: (width: number, height: number) => void;
  onFailed: (label: string, failed: boolean) => void;
}

/** One picture. When its source changes, the old one stays until the new one has loaded. */
function Drawing({ picture, style, onSize, onFailed }: DrawingProps) {
  const [shown, setShown] = useState(picture.src);
  const sources = shown === picture.src ? [shown] : [shown, picture.src];
  return sources.map((src) => (
    <img
      key={src}
      src={src}
      alt={src === shown ? picture.label : ''}
      draggable={false}
      onLoad={(e) => {
        onSize(e.currentTarget.naturalWidth, e.currentTarget.naturalHeight);
        onFailed(picture.label, false);
        if (src === picture.src) setShown(src);
      }}
      onError={() => {
        if (src === picture.src) onFailed(picture.label, true);
      }}
      style={src === shown ? style : { visibility: 'hidden' }}
    />
  ));
}

export function Canvas(props: Props) {
  const { pictures, label, className, area, overlay, onPick, focus, onFocused, camera, onCamera } = props;
  const box = useRef<HTMLDivElement>(null);
  const drag = useRef<{ id: number; x: number; y: number; moved: boolean } | null>(null);
  const [loaded, setLoaded] = useState<Size | null>(null);
  const [width, height] = [area?.[2], area?.[3]];
  // The browser rounds the size of a picture to whole pixels, which would put the overlay beside it.
  const size = useMemo(
    () => (loaded && width && height ? { width: width * PX_PER_MM, height: height * PX_PER_MM } : loaded),
    [loaded, width, height],
  );
  const [failed, setFailed] = useState<string[]>([]);
  const latest = useRef(camera);
  useLayoutEffect(() => {
    latest.current = camera;
  }, [camera]);

  const move = useCallback(
    (next: Camera) => {
      // Several events can arrive before the next render; each builds on the one before.
      latest.current = next;
      onCamera(next);
    },
    [onCamera],
  );

  const fit = useCallback(() => {
    const view = box.current;
    if (!view || !size) return;
    const scale = clamp(
      Math.min((view.clientWidth - 2 * MARGIN) / size.width, (view.clientHeight - 2 * MARGIN) / size.height),
    );
    move({
      fitted: true,
      scale,
      x: (view.clientWidth - size.width * scale) / 2,
      y: (view.clientHeight - size.height * scale) / 2,
    });
  }, [move, size]);

  /** Zooms, keeping the point (x, y) of the view where it is. */
  const zoom = useCallback(
    (factor: number, x?: number, y?: number) => {
      const view = box.current;
      const from = latest.current;
      if (!view || !from) return;
      const cx = x ?? view.clientWidth / 2;
      const cy = y ?? view.clientHeight / 2;
      const scale = clamp(from.scale * factor);
      const k = scale / from.scale;
      move({ scale, x: cx - (cx - from.x) * k, y: cy - (cy - from.y) * k });
    },
    [move],
  );

  // Runs once at the start too, which makes the first fit.
  useEffect(() => {
    const view = box.current;
    if (!view || !size) return;
    const observer = new ResizeObserver(() => {
      if (!latest.current || latest.current.fitted) fit();
    });
    observer.observe(view);
    return () => observer.disconnect();
  }, [fit, size]);

  useEffect(() => {
    const view = box.current;
    if (!focus || !view || !size || !area) return;
    const [left, top, right, bottom] = focus.box;
    const [wide, high] = [Math.max(right - left, 2), Math.max(bottom - top, 2)].map((l) => l * PX_PER_MM * focus.room);
    const fits = Math.min(view.clientWidth / size.width, view.clientHeight / size.height);
    const scale = clamp(Math.max(fits, Math.min(view.clientWidth / (wide ?? 1), view.clientHeight / (high ?? 1))));
    const place = (middle: number, start: number, length: number) => length / 2 - (middle - start) * PX_PER_MM * scale;
    move({
      scale,
      x: place((left + right) / 2, area[0], view.clientWidth),
      y: place((top + bottom) / 2, area[1], view.clientHeight),
    });
    onFocused();
  }, [area, focus, move, onFocused, size]);

  // React attaches wheel listeners as passive ones, which cannot stop the page from zooming.
  useEffect(() => {
    const view = box.current;
    if (!view) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const rect = view.getBoundingClientRect();
      const lines = e.deltaMode === WheelEvent.DOM_DELTA_LINE ? 16 : 1;
      const speed = e.ctrlKey ? 0.01 : 0.0015;
      zoom(Math.exp(-e.deltaY * lines * speed), e.clientX - rect.left, e.clientY - rect.top);
    };
    view.addEventListener('wheel', onWheel, { passive: false });
    return () => view.removeEventListener('wheel', onWheel);
  }, [zoom]);

  const pan = (dx: number, dy: number) => {
    const from = latest.current;
    if (from) move({ scale: from.scale, x: from.x + dx, y: from.y + dy });
  };

  const pick = (e: React.PointerEvent) => {
    const from = latest.current;
    if (!area || !from) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const px = PX_PER_MM * from.scale;
    const at: Point = [area[0] + (e.clientX - rect.left - from.x) / px, area[1] + (e.clientY - rect.top - from.y) / px];
    onPick(at, REACH_PX / px);
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const actions: Record<string, () => void> = {
      '+': () => zoom(1.25),
      '=': () => zoom(1.25),
      '-': () => zoom(0.8),
      '0': fit,
      f: fit,
      ArrowLeft: () => pan(KEY_PAN, 0),
      ArrowRight: () => pan(-KEY_PAN, 0),
      ArrowUp: () => pan(0, KEY_PAN),
      ArrowDown: () => pan(0, -KEY_PAN),
    };
    const action = actions[e.key];
    if (action) {
      e.preventDefault();
      action();
    }
  };

  const onSize = useCallback((width: number, height: number) => {
    if (!width || !height) return;
    setLoaded((old) => (old?.width === width && old.height === height ? old : { width, height }));
  }, []);
  const onFailed = useCallback((name: string, is: boolean) => {
    setFailed((old) => (old.includes(name) === is ? old : is ? [...old, name] : old.filter((n) => n !== name)));
  }, []);

  const style: CSSProperties =
    size && camera
      ? {
          width: size.width * camera.scale,
          height: size.height * camera.scale,
          transform: `translate(${camera.x}px, ${camera.y}px)`,
        }
      : { visibility: 'hidden' };

  return (
    <div className="canvas-frame">
      <div
        ref={box}
        className={`canvas ${className}`}
        role="group"
        aria-label={`${label}. Arrow keys pan, plus and minus zoom, F fits.`}
        tabIndex={0}
        onKeyDown={onKeyDown}
        onPointerDown={(e) => {
          if (e.button > 1) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          drag.current = { id: e.pointerId, x: e.clientX, y: e.clientY, moved: false };
        }}
        onPointerMove={(e) => {
          const from = drag.current;
          if (from?.id !== e.pointerId) return;
          if (!from.moved && Math.hypot(e.clientX - from.x, e.clientY - from.y) < CLICK_PX) return;
          pan(e.clientX - from.x, e.clientY - from.y);
          drag.current = { id: e.pointerId, x: e.clientX, y: e.clientY, moved: true };
        }}
        onPointerUp={(e) => {
          if (e.button === 0 && drag.current?.id === e.pointerId && !drag.current.moved) pick(e);
        }}
        onLostPointerCapture={() => {
          drag.current = null;
        }}
      >
        {pictures.map((p) => (
          <Drawing
            key={p.id}
            picture={p}
            onSize={onSize}
            onFailed={onFailed}
            style={style}
          />
        ))}
        {area && overlay && (
          <svg className="overlay" aria-hidden="true" viewBox={area.join(' ')} preserveAspectRatio="none" style={style}>
            {overlay}
          </svg>
        )}
      </div>
      {failed.length > 0 && (
        <p className="canvas-note" role="alert">
          Could not show {failed.join(', ')}.
        </p>
      )}
      <div className="zoom" role="toolbar" aria-label="Zoom">
        <button type="button" onClick={() => zoom(0.8)} aria-label="Zoom out">
          −
        </button>
        <button type="button" onClick={fit}>
          Fit
        </button>
        <button type="button" onClick={() => zoom(1.25)} aria-label="Zoom in">
          +
        </button>
      </div>
    </div>
  );
}
