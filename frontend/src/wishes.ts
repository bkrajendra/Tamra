/** What the user can say about a new project before it is made. Everything can stay open. */
export const WISHES = [
  { id: 'units', label: 'Units', options: ['Millimetres', 'Inches and mils'] },
  { id: 'smallest', label: 'Smallest parts', options: ['0201 (0603 metric)', '0402 (1005 metric)', '0603 (1608 metric)', '0805 (2012 metric)', 'Through-hole where possible'] },
  { id: 'assembly', label: 'Assembly', options: ['By hand', 'By the manufacturer', 'Both'] },
  { id: 'layers', label: 'Copper layers', options: ['2', '4', '6'] },
  { id: 'size', label: 'Largest size', placeholder: '50 × 30 mm' },
  { id: 'quantity', label: 'Quantity', placeholder: '10' },
  { id: 'budget', label: 'Budget per board', placeholder: '₹500' },
] as const;

export type Wishes = Partial<Record<(typeof WISHES)[number]['id'], string>>;

/** The text that the project keeps for the assistant, or nothing if all is open. */
export function wishesText(name: string, wishes: Wishes): string | null {
  const lines = WISHES.flatMap(({ id, label }) => {
    const value = wishes[id]?.replace(/\s+/g, ' ').trim();
    return value ? [`- ${label}: ${value}`] : [];
  });
  if (lines.length === 0) return null;
  return `# Preferences for ${name}\n\nWhat the user chose for this project. Change it here at any time.\n\n${lines.join('\n')}\n`;
}
