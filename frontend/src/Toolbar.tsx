import {
  Camera,
  Expand,
  Grid3x3,
  Hand,
  Layers,
  Minus,
  MousePointer2,
  PanelRight,
  Plus,
  Scan,
  ZoomIn,
  ZoomOut,
  type LucideIcon,
} from 'lucide-react';
import type { RefObject } from 'react';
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
  right: boolean;
  onRight: (shown: boolean) => void;
  onPicture: () => void;
}

export function Toolbar(props: Props) {
  const { view, controls, ready, tool, onTool, grid, onGrid, left, onLeft, right, onRight, onPicture } = props;
  return (
    <div className="card toolbar" role="toolbar" aria-label="Tools">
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
      <span className="gap" />
      <IconButton Icon={PanelRight} label="Side panel" pressed={right} onClick={() => onRight(!right)} />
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
    <div className="zoom" role="toolbar" aria-label="Zoom">
      <div>
        <IconButton Icon={Minus} label="Zoom out" onClick={() => controls.current?.zoom(ZOOM_OUT)} />
        <button type="button" className="percent" title="Fit" onClick={() => controls.current?.fit()}>
          {percent === null ? 'Fit' : `${percent}%`}
        </button>
        <IconButton Icon={Plus} label="Zoom in" onClick={() => controls.current?.zoom(ZOOM_IN)} />
      </div>
      <div>
        <IconButton Icon={Expand} label="Full screen" onClick={onFullScreen} />
      </div>
    </div>
  );
}
