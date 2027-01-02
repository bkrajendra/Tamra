import type { Tool } from './agent';

export const fileName = (path: string) => path.split(/[\\/]/).at(-1) ?? path;

export function inputOf(tool: Tool, key: string): string | null {
  const value = typeof tool.input === 'object' && tool.input !== null ? (tool.input as Record<string, unknown>)[key] : null;
  return typeof value === 'string' ? value : null;
}

const isSet = (tool: Tool, key: string) =>
  typeof tool.input === 'object' && tool.input !== null && (tool.input as Record<string, unknown>)[key] === true;

/** A tool call in a few words. */
export function nameOf(tool: Tool): string {
  if (typeof tool.kind === 'object') return NAMES[tool.name] ?? tool.name.replaceAll('_', ' ');
  const files = tool.files.map(fileName).filter((f) => f !== '.');
  switch (tool.kind) {
    case 'read': {
      const pattern = inputOf(tool, 'pattern');
      return pattern ? `Search ${pattern}` : `Read ${files.join(', ')}`;
    }
    case 'write':
      return `Write ${files.join(', ')}`;
    case 'shell':
      return inputOf(tool, 'description') ?? 'Run a command';
    case 'other':
      return tool.name === 'ToolSearch' ? 'Look up tools' : tool.name;
  }
}

/** The tools of kicad-ai-mcp that ask, and those for datasheets, as they are called in the conversation. */
const NAMES: Record<string, string> = {
  sch_save: 'Save the schematic',
  pcb_save: 'Save the board',
  sch_apply_plan: 'Change the schematic',
  pcb_apply_plan: 'Change the board',
  lib_apply_plan: 'Add to the libraries',
  sch_set_field: 'Change a field',
  checkpoint_create: 'Make a checkpoint',
  checkpoint_restore: 'Go back to a checkpoint',
  readiness_accept: 'Accept a finding',
  pcb_fab_package: 'Make the manufacturing files',
  bom_export: 'Export the bill of materials',
  sch_export_netlist: 'Export the netlist',
  pcb_export: 'Export the board',
  datasheet_list: 'Look for datasheets',
  datasheet_read: 'Read a datasheet',
  datasheet_get: 'Get a datasheet',
};

export interface Question {
  title: string;
  /** What happens then. */
  text: string;
  /** The button that agrees. */
  yes: string;
}

const once = (title: string, text: string): Question => ({ title, text, yes: 'Allow once' });

/** A change can also be saved and checked in the same step. */
function applying(tool: Tool, where: string, files: string, check: 'ERC' | 'DRC'): Question {
  const [saves, checks] = [isSet(tool, 'save'), isSet(tool, 'check')];
  const then = saves ? ' and saved' : ', and not saved yet';
  return {
    title: `Do you want to make this change ${where}?`,
    text: `It is made${files ? ` in ${files}` : ''}${then}.${checks ? ` Then KiCad runs ${check} and the assistant sees what is new.` : ''}`,
    yes: saves && checks ? `Apply, save and run ${check}` : saves ? 'Apply and save' : checks ? `Apply and run ${check}` : 'Allow once',
  };
}

/** What the user is asked before a tool runs. */
export function questionOf(tool: Tool): Question {
  const files = tool.files.map(fileName).join(', ');
  if (typeof tool.kind !== 'object') {
    switch (tool.kind) {
      case 'read':
        return once('Do you want to allow reading outside this project?', `The assistant wants to read ${tool.files.join(', ') || 'a file'}.`);
      case 'write':
        return once(`Do you want to write ${files || 'a file'}?`, 'The assistant wants to change this file on your disk.');
      case 'shell':
        return once('Do you want to run this command?', inputOf(tool, 'description') ?? 'It runs on your computer with your rights.');
      case 'other':
        if (tool.name === 'WebFetch') return once('Do you want to open a web page?', `The assistant wants to read ${inputOf(tool, 'url') ?? 'a page'}.`);
        if (tool.name === 'WebSearch') return once('Do you want to search the web?', `The assistant wants to search for “${inputOf(tool, 'query') ?? ''}”.`);
        return once(`Do you want to allow ${tool.name}?`, 'The assistant wants to use this tool.');
    }
  }
  const to = files ? ` to ${files}` : '';
  const discards = 'Changes that are not saved are lost.';
  switch (tool.name) {
    case 'sch_save':
      return { title: 'Do you want to save the schematic?', text: `The assistant's changes are written${to}. Until then they exist only in this conversation.`, yes: 'Save' };
    case 'pcb_save':
      return { title: 'Do you want to save the board?', text: `The assistant's changes are written${to}. Until then they exist only in this conversation.`, yes: 'Save' };
    case 'sch_apply_plan':
      return applying(tool, 'in the schematic', files, 'ERC');
    case 'pcb_apply_plan':
      return applying(tool, 'on the board', files, 'DRC');
    case 'sch_set_field':
      return once('Do you want to change this field?', `It is changed${files ? ` in ${files}` : ''}, and not saved yet.`);
    case 'lib_apply_plan':
      return once('Do you want to add this to the libraries?', 'Symbols, footprints or 3D models are written to the library that the details name.');
    case 'checkpoint_create':
      return once('Do you want to make a checkpoint?', 'The state of the project is kept, so that you can go back to it.');
    case 'checkpoint_restore':
      return once('Do you want to go back to a checkpoint?', 'The files of the project are replaced by those of the checkpoint. Later changes are lost.');
    case 'readiness_accept':
      return once('Do you want to accept this finding?', 'The review does not hold it against the design any more.');
    case 'pcb_fab_package':
      return once('Do you want to make the manufacturing files?', 'Gerbers, drill files, parts list and placement are written to the folder fab of the project.');
    case 'datasheet_get':
      return once(
        'Do you want to get this datasheet?',
        `${inputOf(tool, 'url') ?? 'The file'} is downloaded to the folder docs/datasheets of the project. If you publish the project, check first that the maker allows you to pass it on.`,
      );
    case 'session_open':
    case 'pcb_open':
      if (isSet(tool, 'create')) return once('Do you want to create a new design file?', `The assistant wants to create ${fileName(inputOf(tool, 'schematic_path') ?? inputOf(tool, 'pcb_path') ?? 'a file')}.`);
      return once('Do you want to open a design outside this project?', `The assistant wants to open ${inputOf(tool, 'schematic_path') ?? inputOf(tool, 'pcb_path') ?? 'another design'}.`);
    case 'session_close':
    case 'pcb_close':
      return once('Do you want to close the design without saving?', discards);
    case 'session_reload':
    case 'pcb_reload':
      return once('Do you want to load the design again without saving?', discards);
  }
  return once(`Do you want to allow “${nameOf(tool)}”?`, `The assistant wants to use this tool of ${tool.kind.mcp}${files ? ` with ${files}` : ''}.`);
}

/** The document that a tool works on, if it plans, changes or saves one. Looking something up does not count. */
export function placeOf(tool: Tool): 'schematic' | 'board' | null {
  if (typeof tool.kind !== 'object' || tool.kind.mcp !== 'kicad-ai-mcp') return null;
  const [, kind] = /^(sch|pcb)_(?:.*_plan|plan_changes|save|set_field)$/.exec(tool.name) ?? [];
  return kind === 'sch' ? 'schematic' : kind === 'pcb' ? 'board' : null;
}
