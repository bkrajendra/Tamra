import type { Host } from './api';
import { AppearanceSettings } from './AppearanceSettings';
import { HistorySettings } from './Changed';
import { Dialog } from './Dialog';
import { ChatSettings } from './Providers';
import { SkillSettings } from './SkillSettings';
import { ToolList } from './ToolList';
import { UpdateSettings } from './Updates';

interface Props {
  host: Host;
  onClose: () => void;
}

export function SettingsDialog({ host, onClose }: Props) {
  return (
    <Dialog title="Settings" className="settings" onClose={onClose}>
      <div className="scroll">
        <h3>Appearance</h3>
        <AppearanceSettings />
        <h3>Tools</h3>
        <ToolList tools={host.tools} settings={host.settings} />
        <h3>Chat</h3>
        <ChatSettings host={host} />
        {host.settings.chat && (
          <>
            <h3>Skills</h3>
            <SkillSettings />
          </>
        )}
        {host.open && (
          <>
            <h3>Undo</h3>
            <HistorySettings />
          </>
        )}
        <h3>Updates</h3>
        <UpdateSettings version={host.version} update={host.update} settings={host.settings} />
      </div>
    </Dialog>
  );
}
