import { Check } from 'lucide-react';
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';

export interface Command {
  label: string;
  /** A longer text for the pointer, such as a full path. */
  title?: string;
  shortcut?: string;
  /** Set for something that is on or off. */
  checked?: boolean;
  disabled?: boolean;
  run: () => void;
}

/** A command, a line between groups, or a group's name. */
export type MenuItem = Command | '-' | { heading: string };

const isCommand = (item: MenuItem): item is Command => item !== '-' && 'run' in item;

function List({ label, items, onDone }: { label: string; items: MenuItem[]; onDone: () => void }) {
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    list.current?.querySelector<HTMLElement>('button:enabled')?.focus();
  }, []);
  const onKeyDown = (e: KeyboardEvent) => {
    const buttons = [...(list.current?.querySelectorAll<HTMLElement>('button:enabled') ?? [])];
    const at = buttons.indexOf(document.activeElement as HTMLElement);
    const next = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: -1 }[e.key];
    if (next === undefined) return;
    e.preventDefault();
    buttons.at(next % buttons.length)?.focus();
  };
  return (
    <div ref={list} className="menu" role="menu" aria-label={label} onKeyDown={onKeyDown}>
      {items.map((item, i) =>
        item === '-' ? (
          <hr key={i} />
        ) : isCommand(item) ? (
          <button
            key={i}
            type="button"
            role={item.checked === undefined ? 'menuitem' : 'menuitemcheckbox'}
            aria-checked={item.checked}
            tabIndex={-1}
            title={item.title}
            disabled={item.disabled}
            onClick={() => {
              onDone();
              item.run();
            }}
          >
            <span className="tick">{item.checked && <Check size={14} aria-hidden="true" />}</span>
            <span className="label">{item.label}</span>
            {item.shortcut && <kbd>{item.shortcut}</kbd>}
          </button>
        ) : (
          <p key={i}>{item.heading}</p>
        ),
      )}
    </div>
  );
}

/** Calls `onClose` for a press outside of the element, and for Escape. */
function useDismiss(open: boolean, onClose: () => void) {
  const around = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  useEffect(() => {
    close.current = onClose;
  });
  useEffect(() => {
    if (!open) return;
    const onDown = (e: PointerEvent) => {
      if (!around.current?.contains(e.target as Node)) close.current();
    };
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key !== 'Escape' && e.key !== 'Tab') return;
      // Escape also clears what is picked, which is not meant here.
      if (e.key === 'Escape') e.stopPropagation();
      around.current?.querySelector<HTMLElement>('[aria-expanded="true"]')?.focus();
      close.current();
    };
    document.addEventListener('pointerdown', onDown, true);
    document.addEventListener('keydown', onKey, true);
    return () => {
      document.removeEventListener('pointerdown', onDown, true);
      document.removeEventListener('keydown', onKey, true);
    };
  }, [open]);
  return around;
}

interface MenuButtonProps {
  /** Names the button where its content does not. */
  label: string;
  className?: string;
  /** Opens above the button, for one at the bottom of the window. */
  up?: boolean;
  /** Lines up the menu's end with the button's. */
  end?: boolean;
  items: MenuItem[];
  onOpen?: () => void;
  children: ReactNode;
}

export function MenuButton({ label, className, up, end, items, onOpen, children }: MenuButtonProps) {
  const [open, setOpen] = useState(false);
  const around = useDismiss(open, () => setOpen(false));
  return (
    <div ref={around} className={['menu-place', up && 'up', end && 'end'].filter(Boolean).join(' ')}>
      <button
        type="button"
        className={className}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={label}
        title={label}
        onClick={() => {
          if (!open) onOpen?.();
          setOpen(!open);
        }}
      >
        {children}
      </button>
      {open && <List label={label} items={items} onDone={() => setOpen(false)} />}
    </div>
  );
}

export interface Menu {
  label: string;
  items: MenuItem[];
}

/** The menus in the top bar. With one open, the others open as the pointer reaches them. */
export function MenuBar({ menus, onOpen }: { menus: Menu[]; onOpen: () => void }) {
  const [open, setOpen] = useState<number | null>(null);
  const around = useDismiss(open !== null, () => setOpen(null));
  return (
    <div
      ref={around}
      className="menubar"
      role="menubar"
      aria-label="Menus"
      onKeyDown={(e) => {
        const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
        if (!step) return;
        e.preventDefault();
        const at = open ?? [...e.currentTarget.children].findIndex((c) => c.contains(document.activeElement));
        const next = (at + step + menus.length) % menus.length;
        if (open === null) e.currentTarget.children[next]?.querySelector('button')?.focus();
        else setOpen(next);
      }}
    >
      {menus.map(({ label, items }, i) => (
        <div key={label} className="menu-place">
          <button
            type="button"
            role="menuitem"
            aria-haspopup="menu"
            aria-expanded={open === i}
            onClick={() => {
              if (open === null) onOpen();
              setOpen(open === i ? null : i);
            }}
            onPointerEnter={() => open !== null && setOpen(i)}
          >
            {label}
          </button>
          {open === i && <List label={label} items={items} onDone={() => setOpen(null)} />}
        </div>
      ))}
    </div>
  );
}
