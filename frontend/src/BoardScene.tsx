import { lazy, Suspense, useEffect, useState, type Ref } from 'react';
import { makeScene, type Project } from './api';
import type { Controls, Tool } from './controls';
import type { Seen } from './look';
import { SceneLoading } from './SceneLoading';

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

interface Props {
  project: Project;
  look: Seen;
  tool: Tool;
  controls: Ref<Controls>;
}

/** The board in 3D. While it is on screen, it follows the design. */
export function BoardScene({ project, look, tool, controls }: Props) {
  const { scene, board, exporter } = project;
  const [refused, setRefused] = useState(false);
  /** The 3D view is on screen, or says why it cannot be. */
  const [settled, setSettled] = useState(false);
  const [covered, setCovered] = useState(true);
  const due = isDue(project) && exporter.state === 'available';
  const ask = () =>
    makeScene().then(
      () => setRefused(false),
      () => setRefused(true),
    );
  useEffect(() => {
    if (due) void ask();
  }, [due]);

  const failed = !scene.making && (refused ? 'The 3D export could not be started.' : scene.failed?.message);
  if (!scene.shown) {
    if (exporter.state === 'missing') return <p className="message">{exporter.message}</p>;
    if (board.status.state === 'failed') return <p className="message">{board.status.message}</p>;
    if (failed) {
      return (
        <div className="message" role="alert">
          <p>{failed}</p>
          <button type="button" className="button" onClick={ask}>
            Try again
          </button>
        </div>
      );
    }
  }
  return (
    <>
      {scene.shown && (
        <Suspense>
          <Scene asset={scene.shown.asset} look={look} tool={tool} controls={controls} onSettled={() => setSettled(true)} />
        </Suspense>
      )}
      {covered && (
        <SceneLoading
          board={board}
          look={look}
          message={scene.shown ? 'Opening the 3D view' : 'KiCad is making the 3D view'}
          hint={scene.shown ? undefined : 'This can take a minute.'}
          done={settled}
          onGone={() => setCovered(false)}
        />
      )}
    </>
  );
}
