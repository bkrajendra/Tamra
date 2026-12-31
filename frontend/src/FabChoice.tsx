import { useEffect, useState } from 'react';
import { readFabs, type FabProfile, type Fabs } from './api';

/** What the choice says when the project's own copy stays as it is. */
export const KEPT = '(kept)';

const NAMES: Record<string, string> = {
  track_width: 'Track width',
  track_gap: 'Track to track',
  smd_pad_gap: 'SMD pad to pad',
  hole: 'Hole',
  via_hole: 'Via hole',
  via_diameter: 'Via diameter',
  via_ring: 'Copper around a via hole',
  pad_ring: 'Copper around a plated pad hole',
  npth_pad_ring: 'Copper around an unplated pad hole',
  via_hole_to_hole: 'Via hole to via hole',
  pad_hole_to_hole: 'Pad hole to pad hole',
  via_hole_to_copper: 'Via hole to copper',
  pad_hole_to_copper: 'Pad hole to copper',
  npth_to_copper: 'Unplated hole to copper',
  inner_via_hole_to_copper: 'Via hole to copper, inner layers',
  inner_pad_hole_to_copper: 'Pad hole to copper, inner layers',
  plated_slot_width: 'Plated slot width',
  npth_slot_width: 'Unplated slot width',
  copper_to_edge: 'Copper to board edge',
  copper_to_v_cut: 'Copper to V-cut',
  mask_web: 'Solder mask between openings',
  mask_to_copper: 'Mask opening to copper',
  silk_line: 'Silkscreen line',
  silk_height: 'Silkscreen text height',
  silk_to_pad: 'Silkscreen to pad',
};

interface Props {
  /** The copy in the project, if there is one. */
  kept?: FabProfile | null;
  /** The id of a profile, `KEPT`, or empty for none. */
  value: string;
  onChoose: (value: string) => void;
}

/** Whether the project's copy says the same as the profile that is offered under its id. */
const same = (a: FabProfile, b: FabProfile) => JSON.stringify(a) === JSON.stringify(b);

/** The fabs to choose from, and the limits of the one that is chosen. */
export function FabChoice({ kept = null, value, onChoose }: Props) {
  const [fabs, setFabs] = useState<Fabs | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    let done = false;
    readFabs().then(
      (read) => !done && setFabs(read),
      (failure: Error) => !done && setProblem(failure.message),
    );
    return () => {
      done = true;
    };
  }, []);
  const profiles = fabs?.profiles ?? [];
  const offered = kept && profiles.find((p) => p.id === kept.id);
  const differs = kept !== null && fabs !== null && !(offered && same(offered, kept));
  const shown = value === KEPT ? kept : profiles.find((p) => p.id === value);
  const makers = [...new Set(profiles.map((p) => p.fab))];
  return (
    <div className="fab-choice">
      <label>
        Board made by
        <select className="field" value={value} disabled={fabs === null} onChange={(e) => onChoose(e.target.value)}>
          <option value="">Not decided</option>
          {kept && (
            <option value={KEPT}>
              {kept.fab}: {kept.service}
              {differs && ' (this project’s copy)'}
            </option>
          )}
          {makers.map((maker) => (
            <optgroup key={maker} label={maker}>
              {profiles
                .filter((p) => p.fab === maker && (differs || p.id !== kept?.id))
                .map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.fab}: {p.service}
                  </option>
                ))}
            </optgroup>
          ))}
        </select>
      </label>
      {value === KEPT && differs && offered && (
        <p>Tamra now has other limits for this fab, checked on {offered.checked}. To use them, choose the fab again in the list.</p>
      )}
      {shown?.old && <p>These limits were checked on {shown.checked}. The fab may have changed them since.</p>}
      {shown && <Limits of={shown} />}
      {fabs?.problems.map((why) => (
        <p key={why} className="bad">
          {why}
        </p>
      ))}
      {problem && (
        <p className="bad" role="alert">
          {problem}
        </p>
      )}
    </div>
  );
}

function Limits({ of }: { of: FabProfile }) {
  const limits = Object.entries(of.limits);
  const pages = [...new Set(limits.map(([, limit]) => limit.source))];
  const size = of.board_size;
  const thick = of.board_thickness;
  return (
    <details>
      <summary>Limits, checked on {of.checked}</summary>
      <table>
        <thead>
          <tr>
            <th>In mm</th>
            <th>At least</th>
            <th>Better</th>
          </tr>
        </thead>
        <tbody>
          {limits.map(([id, { min, advised, note, worked_out }]) => (
            <tr key={id}>
              <th scope="row">
                {NAMES[id] ?? id}
                {(note || worked_out) && <small>{[worked_out && `Worked out: ${worked_out}`, note].filter(Boolean).join(' ')}</small>}
              </th>
              <td>{min}</td>
              <td>{advised ?? ''}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {size && (
        <p>
          Board size: {size.min && `${size.min.join(' × ')} to `}
          {!size.min && 'up to '}
          {size.max.join(' × ')} mm. {size.note}
        </p>
      )}
      {thick && (
        <p>
          Board thickness: {thick.offered?.length ? thick.offered.join(', ') : `${thick.min} to ${thick.max}`} mm. {thick.note}
        </p>
      )}
      {of.open && of.open.length > 0 && (
        <>
          <h4>Ask the fab about</h4>
          <ul>
            {of.open.map(({ what, why }) => (
              <li key={what}>
                {what}: {why}
              </li>
            ))}
          </ul>
        </>
      )}
      <p>
        From{' '}
        {pages.map((page, i) => (
          <span key={page}>
            {i > 0 && ', '}
            <a href={page} target="_blank" rel="noopener noreferrer">
              {page.replace('https://', '')}
            </a>
          </span>
        ))}
      </p>
    </details>
  );
}
