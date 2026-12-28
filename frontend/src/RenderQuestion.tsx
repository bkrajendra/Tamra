import { Dialog } from './Dialog';
import type { Quality } from './look';

const ANSWERS: { id: Quality; label: string; text: string }[] = [
  {
    id: 'realistic',
    label: 'Realistic',
    text: 'Copper, solder mask and board edges as they look in real life, with shadows and reflections. Needs a good graphics chip and more battery.',
  },
  { id: 'standard', label: 'Standard', text: 'Plain colours and light. Quick on any computer.' },
];

interface Props {
  onChoose: (quality: Quality) => void;
  /** Without an answer, so it is asked again another time. */
  onClose: () => void;
}

/** Asked once, before the board is first seen in 3D. */
export function RenderQuestion({ onChoose, onClose }: Props) {
  return (
    <Dialog title="How should the 3D view look?" className="render-question" onClose={onClose}>
      <div className="answers">
        {ANSWERS.map(({ id, label, text }) => (
          <button key={id} type="button" onClick={() => onChoose(id)}>
            <img src={`/look-${id}.webp`} alt="" width={640} height={400} />
            <strong>{label}</strong>
            <span>{text}</span>
          </button>
        ))}
      </div>
      <p className="quiet">You can switch at any time, at the top right of the 3D view.</p>
    </Dialog>
  );
}
