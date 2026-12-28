import { ChevronLeft, ChevronRight } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';

/** The tabs in one row. When they need more room than there is, arrows scroll them. */
export function TabStrip({ current, children }: { current: string; children: ReactNode }) {
  const strip = useRef<HTMLDivElement>(null);
  const view = useRef<HTMLDivElement>(null);
  const row = useRef<HTMLDivElement>(null);
  const [overflows, setOverflows] = useState(false);
  const [more, setMore] = useState({ left: false, right: false });

  const measure = () => {
    if (!strip.current || !view.current || !row.current) return;
    // Against the whole strip, as the arrows themselves take room from the tabs.
    setOverflows(row.current.offsetWidth > strip.current.clientWidth);
    const { scrollLeft, clientWidth, scrollWidth } = view.current;
    // Zoomed browsers scroll by fractions, and may stop just short of the end.
    const left = scrollLeft > 1;
    const right = scrollLeft + clientWidth < scrollWidth - 1;
    setMore((was) => (was.left === left && was.right === right ? was : { left, right }));
  };

  const showCurrent = () =>
    row.current?.querySelector('[data-current="true"]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });

  useEffect(() => {
    let width = 0;
    const observer = new ResizeObserver(() => {
      measure();
      const now = strip.current?.clientWidth ?? 0;
      if (now !== width) showCurrent();
      width = now;
    });
    for (const part of [strip, view, row]) if (part.current) observer.observe(part.current);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    showCurrent();
  }, [current, overflows]);

  const scroll = (direction: 1 | -1) => {
    const width = view.current?.clientWidth ?? 0;
    view.current?.scrollBy({ left: direction * Math.max(120, width * 0.7) });
  };

  return (
    <div ref={strip} className="tab-strip">
      {overflows && (
        <button type="button" className="icon" aria-label="Scroll tabs left" disabled={!more.left} onClick={() => scroll(-1)}>
          <ChevronLeft size={18} aria-hidden="true" />
        </button>
      )}
      <div ref={view} className="tab-view" onScroll={measure}>
        <div ref={row} className="tab-row">
          {children}
        </div>
      </div>
      {overflows && (
        <button type="button" className="icon" aria-label="Scroll tabs right" disabled={!more.right} onClick={() => scroll(1)}>
          <ChevronRight size={18} aria-hidden="true" />
        </button>
      )}
    </div>
  );
}
