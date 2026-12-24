import { lazy, Suspense, useEffect, useState } from 'react';
import { makeScene, type Project } from './api';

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
export function BoardScene({ project }: { project: Project }) {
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
        <Scene asset={scene.shown.asset} />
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
      <button type="button" className="again" onClick={ask}>
        Try again
      </button>
    </div>
  );
}

/** What the side list shows for the 3D view. */
export function SceneFacts({ project: { scene } }: { project: Project }) {
  const { shown, failed, making } = scene;
  const [refused, setRefused] = useState(false);
  if (!shown) return null;
  const { missingModels } = shown;
  const problem = refused ? 'The 3D export could not be started.' : failed?.message;
  const again = () =>
    makeScene().then(
      () => setRefused(false),
      () => setRefused(true),
    );
  return (
    <>
      <p className="quiet">Drag to turn, scroll to zoom, right-drag to move.</p>
      {problem && !making && (
        <p className="quiet warn" role="alert">
          {problem}
        </p>
      )}
      <button type="button" className="again" disabled={making} onClick={again}>
        Make again
      </button>
      {missingModels.length > 0 && <Missing files={missingModels} />}
    </>
  );
}

function Missing({ files }: { files: string[] }) {
  return (
    <>
      <p className="quiet warn">
        KiCad did not find {files.length} {files.length === 1 ? 'model' : 'models'}, so some parts are
        missing here:
      </p>
      <ul className="missing">
        {files.map((file) => (
          <li key={file} title={file}>
            {file.split(/[\\/]/).at(-1)}
          </li>
        ))}
      </ul>
    </>
  );
}
