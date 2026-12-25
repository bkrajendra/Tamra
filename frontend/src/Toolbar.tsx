import {
  Camera,
  Expand,
  Grid3x3,
  Hand,
  Layers,
  Minus,
  MousePointer2,
  Plus,
  Scan,
  Wrench,
  X,
  ZoomIn,
  ZoomOut,
  type LucideIcon,
} from 'lucide-react';
import { useState, type RefObject } from 'react';
import { SIDES, ZOOM_IN, ZOOM_OUT, type Controls, type Tool } from './controls';
import type { View } from './Workspace';

interface IconButtonProps {
  Icon: LucideIcon;
  label: string;
  pressed?: boolean;
  disabled?: boolean;
  onClick: () => void;
}

function IconButton({ Icon, label, pressed, disabled, onClick }: IconButtonProps) {
  return (
    <button type="button" className="icon" aria-label={label} title={label} aria-pressed={pressed} disabled={disabled} onClick={onClick}>
      <Icon size={20} aria-hidden="true" />
    </button>
  );
}

interface Props {
  view: View;
  controls: RefObject<Controls | null>;
  /** Whether there is a drawing to work on. */
  ready: boolean;
  tool: Tool;
  onTool: (tool: Tool) => void;
  grid: boolean;
  onGrid: (grid: boolean) => void;
  left: boolean;
  onLeft: (shown: boolean) => void;
  onPicture: () => void;
}

/** Floats over the drawing as one button, which opens to the tools and stays open until it is pressed again. */
export function Toolbar(props: Props) {
  const { view, controls, ready, tool, onTool, grid, onGrid, left, onLeft, onPicture } = props;
  const [open, setOpen] = useState(false);
  const Icon = open ? X : Wrench;
  return (
    <div className="floating glass tools-button" data-open={open}>
      <button
        type="button"
        className="icon"
        aria-label="Tools"
        title={open ? 'Close the tools' : 'Tools'}
        aria-expanded={open}
        aria-controls="tools"
        onClick={() => setOpen(!open)}
      >
        <Icon size={20} aria-hidden="true" />
      </button>
      <div id="tools" className="reveal" inert={!open}>
        <div className="toolbar" role="toolbar" aria-label="Tools">
          {view !== 'scene' && (
            <>
              <IconButton Icon={MousePointer2} label="Select (V)" pressed={tool === 'select'} onClick={() => onTool('select')} />
              <IconButton Icon={Hand} label="Pan (H)" pressed={tool === 'pan'} onClick={() => onTool('pan')} />
              <hr />
            </>
          )}
          <IconButton Icon={ZoomIn} label="Zoom in" disabled={!ready} onClick={() => controls.current?.zoom(ZOOM_IN)} />
          <IconButton Icon={ZoomOut} label="Zoom out" disabled={!ready} onClick={() => controls.current?.zoom(ZOOM_OUT)} />
          <IconButton Icon={Scan} label="Fit" disabled={!ready} onClick={() => controls.current?.fit()} />
          <hr />
          {view === 'schematic' && <IconButton Icon={Grid3x3} label="Grid" pressed={grid} onClick={() => onGrid(!grid)} />}
          {view === 'board' && <IconButton Icon={Layers} label="Layers" pressed={left} onClick={() => onLeft(!left)} />}
          {view === 'scene' && (
            <>
              <div className="segments" role="group" aria-label="Look from">
                {SIDES.map((side) => (
                  <button key={side} type="button" disabled={!ready} onClick={() => controls.current?.look?.(side)}>
                    {side}
                  </button>
                ))}
              </div>
              <hr />
              <IconButton Icon={Camera} label="Save as a picture" disabled={!ready} onClick={onPicture} />
            </>
          )}
        </div>
      </div>
    </div>
  );
}

interface ZoomBarProps {
  controls: RefObject<Controls | null>;
  /** 100 is the size on paper. `null` where there is no such size. */
  percent: number | null;
  onFullScreen: () => void;
}

/** Floats over the drawing's corner. */
export function ZoomBar({ controls, percent, onFullScreen }: ZoomBarProps) {
  return (
    <div className="floating zoom" role="toolbar" aria-label="Zoom">
      <div className="glass">
        <IconButton Icon={Minus} label="Zoom out" onClick={() => controls.current?.zoom(ZOOM_OUT)} />
        <button type="button" className="percent" title="Fit" onClick={() => controls.current?.fit()}>
          {percent === null ? 'Fit' : `${percent}%`}
        </button>
        <IconButton Icon={Plus} label="Zoom in" onClick={() => controls.current?.zoom(ZOOM_IN)} />
      </div>
      <div className="glass">
        <IconButton Icon={Expand} label="Full screen" onClick={onFullScreen} />
      </div>
    </div>
  );
}
