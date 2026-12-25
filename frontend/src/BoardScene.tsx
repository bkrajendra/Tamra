import { lazy, Suspense, useEffect, useState, type Ref } from 'react';
import { makeScene, type Project } from './api';
import type { Controls } from './controls';
import type { Look } from './look';

// The 3D library is large, so it is only read when it is needed.
const Scene = lazy(() => import('./Scene'));

/**
 * Whether the scene should be made now: the board changed since the last one, or since the last
 * failure. While the newest board cannot be read, another try would give nothing new.
 */
const isDue = ({ scene, board }: Project) =>
  board.snapshot !== null &&
  !scene.making &&
  !scene.failed?.current &&
  (!scene.shown || (!scene.shown.current && board.update.state === 'current'));

/** The board in 3D. While it is on screen, it follows the design. */
export function BoardScene({ project, look, controls }: { project: Project; look: Look; controls: Ref<Controls> }) {
  const { scene, board, exporter } = project;
  const [refused, setRefused] = useState(false);
  const due = isDue(project) && exporter.state === 'available';
  const ask = () =>
    makeScene().then(
      () => setRefused(false),
      () => setRefused(true),
    );
  useEffect(() => {
    if (due) void ask();
  }, [due]);

  if (scene.shown) {
    return (
      <Suspense fallback={<p className="message">Opening the 3D view…</p>}>
        <Scene asset={scene.shown.asset} look={look} controls={controls} />
      </Suspense>
    );
  }
  if (exporter.state === 'missing') return <p className="message">{exporter.message}</p>;
  if (board.status.state === 'failed') return <p className="message">{board.status.message}</p>;
  const failed = !scene.making && (refused ? 'The 3D export could not be started.' : scene.failed?.message);
  if (!failed) {
    return (
      <p className="message" role="status">
        KiCad is making the 3D view. This can take a minute.
      </p>
    );
  }
  return (
    <div className="message" role="alert">
      <p>{failed}</p>
      <button type="button" className="button" onClick={ask}>
        Try again
      </button>
    </div>
  );
}
