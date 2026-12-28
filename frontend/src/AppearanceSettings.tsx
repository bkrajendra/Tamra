import { changeAppearance, COLORS, THEMES, useAppearance } from './theme';

/** Light or dark, and the colours of the interface. Each choice shows at once. */
export function AppearanceSettings() {
  const { theme, colors, sheets } = useAppearance();
  return (
    <section className="appearance">
      <div role="radiogroup" aria-label="Theme" className="choice">
        <span aria-hidden="true">Theme</span>
        {THEMES.map(({ id, label }) => (
          <label key={id}>
            <input type="radio" name="theme" checked={theme === id} onChange={() => changeAppearance({ theme: id })} />
            {label}
          </label>
        ))}
      </div>
      <div role="radiogroup" aria-label="Colour" className="choice">
        <span aria-hidden="true">Colour</span>
        {COLORS.map(({ id, label }) => (
          <label key={id}>
            <input type="radio" name="colors" checked={colors === id} onChange={() => changeAppearance({ colors: id })} />
            <span className="sample" data-colors={id} aria-hidden="true" />
            {label}
          </label>
        ))}
      </div>
      <label>
        <input
          type="checkbox"
          checked={sheets === 'white'}
          onChange={(e) => changeAppearance({ sheets: e.target.checked ? 'white' : 'follow' })}
        />
        Keep schematic sheets white in the dark theme
      </label>
    </section>
  );
}
