import { useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';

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

interface Props {
  /** Drawn in order, the last on top. All must cover the same area. */
  pictures: Picture[];
  label: string;
  className: string;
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

export function Canvas({ pictures, label, className, camera, onCamera }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const drag = useRef<{ id: number; x: number; y: number } | null>(null);
  const [size, setSize] = useState<Size | null>(null);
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
    setSize((old) => (old?.width === width && old.height === height ? old : { width, height }));
  }, []);
  const onFailed = useCallback((name: string, is: boolean) => {
    setFailed((old) => (old.includes(name) === is ? old : is ? [...old, name] : old.filter((n) => n !== name)));
  }, []);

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
          drag.current = { id: e.pointerId, x: e.clientX, y: e.clientY };
        }}
        onPointerMove={(e) => {
          const from = drag.current;
          if (from?.id !== e.pointerId) return;
          pan(e.clientX - from.x, e.clientY - from.y);
          drag.current = { id: e.pointerId, x: e.clientX, y: e.clientY };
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
            style={
              size && camera
                ? {
                    width: size.width * camera.scale,
                    height: size.height * camera.scale,
                    transform: `translate(${camera.x}px, ${camera.y}px)`,
                  }
                : { visibility: 'hidden' }
            }
          />
        ))}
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
