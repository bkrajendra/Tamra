import type { ReactNode } from 'react';
import type { PageSettings, PageSize } from './api';
import { PagePreview } from './PagePreview';
import { CUSTOM, labelOf, OTHER, SIZES, sizeOf, TEMPLATES, TEXTS, textOf, withText } from './pages';

/** The comments that are seen at once. */
const FEW = 4;

interface Choice {
  settings: PageSettings;
  template: string;
  /** The file of a drawing sheet that is not from Tamra, if the project has one. */
  other?: string | null;
  onTemplate: (template: string) => void;
}

/** The drawing sheets, each shown with the page as it is set. */
export function TemplateChoice({ settings, template, other, onTemplate }: Choice) {
  const all = [...TEMPLATES, ...(other ? [{ id: OTHER, label: other.split('/').at(-1) ?? other, text: null }] : [])];
  return (
    <fieldset className="templates">
      <legend>Template</legend>
      {all.map(({ id, label, text }) => (
        <label key={id} title={text === null ? (other ?? undefined) : undefined}>
          <input type="radio" name="template" checked={template === id} onChange={() => onTemplate(id)} />
          {text === null ? <span className="page-preview">Your own</span> : <PagePreview settings={settings} template={text} />}
          <span>{label}</span>
        </label>
      ))}
    </fieldset>
  );
}

interface Props {
  settings: PageSettings;
  template: string;
  onSettings: (settings: PageSettings, field: string) => void;
  /** Stands beside the name of a field, for a sheet that can have its own. */
  mark?: (field: string) => ReactNode;
}

const today = () => {
  const now = new Date();
  return [now.getFullYear(), now.getMonth() + 1, now.getDate()].map((n) => String(n).padStart(2, '0')).join('-');
};

/** The page and the title block, as KiCad's own window for them has it. */
export function PageForm({ settings, template, onSettings, mark }: Props) {
  const { paper } = settings;
  const custom = paper.size === CUSTOM;
  const setPaper = (change: Partial<PageSize>) => onSettings({ ...settings, paper: { ...paper, ...change } }, 'paper');
  const [width, height] = sizeOf(paper);
  const setSize = (size: string) =>
    // A custom page begins with the size that was chosen before.
    setPaper(size === CUSTOM ? { size, portrait: false, widthMm: width, heightMm: height } : { size, widthMm: null, heightMm: null });
  const text = TEMPLATES.find((t) => t.id === template)?.text;
  const side = (key: 'widthMm' | 'heightMm', label: string) => (
    <label>
      {label} (mm)
      <input
        type="number"
        className="field"
        min={50}
        max={1219.2}
        step="any"
        required
        value={paper[key] ?? ''}
        onChange={(e) => setPaper({ [key]: e.target.value === '' ? null : Number(e.target.value) })}
      />
    </label>
  );
  const field = (of: (typeof TEXTS)[number]) => (
    <div key={of.id} className="page-field">
      <span className="page-label">
        <label htmlFor={`page-${of.id}`}>{labelOf(of, template)}</label>
        {of.id === 'date' && (
          <button type="button" className="link" onClick={() => onSettings(withText(settings, 'date', today()), 'date')}>
            Today
          </button>
        )}
        {mark?.(of.id)}
      </span>
      <input
        id={`page-${of.id}`}
        type="text"
        className="field"
        maxLength={500}
        value={textOf(settings, of.id)}
        onChange={(e) => onSettings(withText(settings, of.id, e.target.value), of.id)}
      />
    </div>
  );
  const [first, comments] = [TEXTS.slice(0, 4), TEXTS.slice(4)];
  const hidden = comments.slice(FEW);
  return (
    <div className="page-columns">
      <div>
        <div className="page-field">
          <span className="page-label">
            <label htmlFor="page-size">Size</label>
            {mark?.('paper')}
          </span>
          <select id="page-size" className="field" value={paper.size} onChange={(e) => setSize(e.target.value)}>
            {SIZES.map(({ id, label, mm: [long, short] }) => (
              <option key={id} value={id}>
                {label} ({short} × {long} mm)
              </option>
            ))}
            <option value={CUSTOM}>Custom</option>
          </select>
        </div>
        {custom ? (
          <div className="page-sides">
            {side('widthMm', 'Width')}
            {side('heightMm', 'Height')}
          </div>
        ) : (
          <label>
            Orientation
            <select
              className="field"
              value={paper.portrait ? 'portrait' : 'landscape'}
              onChange={(e) => setPaper({ portrait: e.target.value === 'portrait' })}
            >
              <option value="landscape">Landscape</option>
              <option value="portrait">Portrait</option>
            </select>
          </label>
        )}
        {text && <PagePreview settings={settings} template={text} label="Preview of the page" />}
      </div>
      <div>
        {first.map(field)}
        {comments.slice(0, FEW).map(field)}
        <details open={hidden.some(({ id }) => textOf(settings, id) !== '') || undefined}>
          <summary>Comments 5 to 9</summary>
          <div>{hidden.map(field)}</div>
        </details>
      </div>
    </div>
  );
}
