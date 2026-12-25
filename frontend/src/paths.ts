/** The project's name and folder, from the path of its file on any system. */
export function placeOf(path: string): { name: string; folder: string } {
  const at = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'));
  return { name: path.slice(at + 1).replace(/\.kicad_\w+$/, ''), folder: path.slice(0, at) };
}

/** The folder that holds the project's own folder, where its neighbours are. */
export function besides(path: string): string | null {
  const { folder } = placeOf(placeOf(path).folder);
  return /^[a-z]:$/i.test(folder) ? `${folder}\\` : folder || null;
}
