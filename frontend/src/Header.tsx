import { ChevronDown, CircleQuestionMark, Menu as MenuIcon, Search, Sparkles } from 'lucide-react';
import type { Projects } from './App';
import type { Project } from './api';
import { Logo } from './Logo';
import { MenuButton } from './Menu';
import { projectItems } from './menus';
import { VIEWS, type Freshness, type View } from './Workspace';

const CONNECTION = {
  none: 'No AI assistant connected',
  connected: 'AI connected',
  lost: 'AI connection lost',
} as const;

interface Props {
  project: Project;
  path: string;
  projects: Projects;
  view: View;
  freshOf: Record<View, Freshness | null>;
  showLeft: boolean;
  onLeft: () => void;
  onView: (view: View) => void;
  onFind: () => void;
  onActivity: () => void;
  onHelp: () => void;
}

export function Header(props: Props) {
  const { project, path, projects, view, freshOf, showLeft } = props;
  const { connection } = project.live;
  return (
    <header>
      <button
        type="button"
        className="icon"
        aria-label="Left panel"
        title="Show or hide the left panel"
        aria-expanded={showLeft}
        onClick={props.onLeft}
      >
        <MenuIcon size={20} aria-hidden="true" />
      </button>
      <div className="brand">
        <Logo />
        <div>
          <strong>Tamra</strong>
          <small>AI-EDA Platform</small>
        </div>
      </div>
      <MenuButton label="Project" className="project" items={projectItems(projects, path)} onOpen={projects.refresh}>
        <span title={path}>{project.name}</span>
        <ChevronDown size={18} aria-hidden="true" />
      </MenuButton>
      <nav className="views" aria-label="Views">
        {VIEWS.map(({ id, label, Icon }) => {
          const fresh = freshOf[id];
          return (
            <button key={id} type="button" aria-pressed={view === id} onClick={() => props.onView(id)}>
              <Icon size={18} aria-hidden="true" />
              {label}
              {/* The view that is shown has its own label over the drawing. */}
              {id !== view && id !== 'scene' && fresh && fresh.state !== 'saved' && (
                <span className="dot" data-state={fresh.state} role="img" aria-label={fresh.label} title={fresh.label} />
              )}
            </button>
          );
        })}
      </nav>
      <div className="actions">
        <button type="button" className="icon" aria-label="Find a part" title="Find a part" onClick={props.onFind}>
          <Search size={20} aria-hidden="true" />
        </button>
        <button
          type="button"
          className="ai"
          aria-label={CONNECTION[connection]}
          title={CONNECTION[connection]}
          onClick={props.onActivity}
        >
          <Sparkles size={16} aria-hidden="true" />
          AI
          <span className="dot" data-state={connection} />
        </button>
        <button type="button" className="icon" aria-label="Keyboard shortcuts" title="Keyboard shortcuts" onClick={props.onHelp}>
          <CircleQuestionMark size={20} aria-hidden="true" />
        </button>
      </div>
    </header>
  );
}
