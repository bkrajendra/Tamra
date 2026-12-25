import type { Settings, Tools } from './api';
import { Dialog } from './Dialog';
import { ToolList } from './ToolList';

interface Props {
  tools: Tools;
  settings: Settings;
  onClose: () => void;
}

export function SettingsDialog({ tools, settings, onClose }: Props) {
  return (
    <Dialog title="Settings" className="settings" onClose={onClose}>
      <div className="scroll">
        <h3>Tools</h3>
        <ToolList tools={tools} settings={settings} />
      </div>
    </Dialog>
  );
}
