import { useEffect, useState } from 'react';
import { readPages, savePages, saveSheetPage, type Pages, type PageSettings, type Sheet } from './api';
import { Dialog } from './Dialog';
import { PageForm, TemplateChoice } from './PageForm';
import { fieldNames, textOf, withText } from './pages';

interface Props {
  /** The sheet file whose page is changed. `null` for the whole project's. */
  file: string | null;
  sheets: Sheet[];
  onSaved: () => void;
  onClose: () => void;
}

/** The page settings of the project or of one sheet, read from the files when the window opens. */
export function PageWindow({ file, sheets, onSaved, onClose }: Props) {
  const [pages, setPages] = useState<Pages | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    let done = false;
    readPages().then(
      (read) => !done && setPages(read),
      (failure: Error) => !done && setProblem(failure.message),
    );
    return () => {
      done = true;
    };
  }, []);
  const save = (work: Promise<void>) => {
    setSaving(true);
    setProblem(null);
    work.then(onSaved, (failure: Error) => {
      setProblem(failure.message);
      setSaving(false);
    });
  };
  const names = (of: string) => sheets.filter((s) => s.file === of).map((s) => s.name);
  const title = file === null ? 'Project settings' : `Page settings of ${names(file).join(' and ')}`;
  return (
    <Dialog title={title} className="page-settings" onClose={onClose}>
      {pages === null ? (
        !problem && <p className="quiet">Reading…</p>
      ) : file === null ? (
        <OfProject pages={pages} names={names} onSave={(settings, template) => save(savePages({ settings, template }))} />
      ) : (
        pages.sheets[file] && (
          <OfSheet pages={pages} file={file} names={names(file)} onSave={(settings, own) => save(saveSheetPage(file, settings, own))} />
        )
      )}
      {problem && (
        <p className="quiet bad" role="alert">
          {problem}
        </p>
      )}
      <div className="buttons">
        <button type="button" className="button" onClick={onClose}>
          Cancel
        </button>
        <button type="submit" form="page-settings" className="button main" disabled={pages === null || saving}>
          {saving ? 'Saving…' : 'Save'}
        </button>
      </div>
    </Dialog>
  );
}

interface ProjectProps {
  pages: Pages;
  names: (file: string) => string[];
  onSave: (settings: PageSettings, template: string) => void;
}

function OfProject({ pages, names, onSave }: ProjectProps) {
  const [settings, setSettings] = useState(pages.project);
  const [template, setTemplate] = useState(pages.template);
  const all = Object.entries(pages.sheets);
  const own = all.filter(([, sheet]) => sheet.own.length > 0);
  const behind = all.filter(([, sheet]) => sheet.behind).flatMap(([file]) => names(file));
  return (
    <form
      id="page-settings"
      className="page-form scroll"
      onSubmit={(e) => {
        e.preventDefault();
        onSave(settings, template);
      }}
    >
      <p>The page and title block of all sheets in the schematic. A sheet can have its own in its properties.</p>
      <TemplateChoice settings={settings} template={template} other={pages.otherTemplate} onTemplate={setTemplate} />
      <PageForm settings={settings} template={template} onSettings={setSettings} />
      {behind.length > 0 && <p>Saving also gives these settings to {behind.join(', ')}, which does not have all of them yet.</p>}
      {own.length > 0 && (
        <div>
          <h3>Sheets that keep their own</h3>
          <ul>
            {own.map(([file, sheet]) => (
              <li key={file}>
                {names(file).join(', ')}: {fieldNames(sheet.own)}
              </li>
            ))}
          </ul>
        </div>
      )}
    </form>
  );
}

interface SheetProps {
  pages: Pages;
  file: string;
  names: string[];
  onSave: (settings: PageSettings, own: string[]) => void;
}

function OfSheet({ pages, file, names, onSave }: SheetProps) {
  const { project } = pages;
  const read = pages.sheets[file]!;
  const [own, setOwn] = useState(read.own);
  // A field that is not its own shows what the project says, also where the file is still behind.
  const [settings, setSettings] = useState(() => own.reduce((all, field) => copied(all, read.settings, field), project));
  const mark = (field: string) =>
    own.includes(field) ? (
      <button
        type="button"
        className="link"
        onClick={() => {
          setOwn(own.filter((f) => f !== field));
          setSettings(copied(settings, project, field));
        }}
      >
        Use the project's
      </button>
    ) : (
      <span className="quiet-text">From the project</span>
    );
  return (
    <form
      id="page-settings"
      className="page-form scroll"
      onSubmit={(e) => {
        e.preventDefault();
        onSave(settings, own);
      }}
    >
      <p>
        What you change here is for this sheet only. The template is the same for all sheets.
        {names.length > 1 && ` ${names.join(' and ')} are drawn from the same file, so they change together.`}
      </p>
      <PageForm
        settings={settings}
        template={pages.template}
        mark={mark}
        onSettings={(next, field) => {
          setSettings(next);
          if (!own.includes(field)) setOwn([...own, field]);
        }}
      />
    </form>
  );
}

const copied = (to: PageSettings, from: PageSettings, field: string): PageSettings =>
  field === 'paper' ? { ...to, paper: from.paper } : withText(to, field, textOf(from, field));
