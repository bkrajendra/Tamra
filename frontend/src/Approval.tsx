import { useState } from 'react';
import type { Plan, Tool } from './agent';
import { PlanView } from './Plan';
import { inputOf, questionOf } from './questions';

/** What a tool works with, for people. */
export function Input({ tool }: { tool: Tool }) {
  const [command, content, diff, before, next] = ['command', 'content', 'diff', 'old_string', 'new_string'].map((k) => inputOf(tool, k));
  const written = content ?? diff;
  if (tool.kind === 'shell' && command) return <pre tabIndex={0}>{command}</pre>;
  if (tool.kind === 'write' && written !== null) {
    return (
      <>
        <p className="path">{tool.files.join(', ')}</p>
        <pre tabIndex={0}>{written}</pre>
      </>
    );
  }
  if (tool.kind === 'write' && before !== null && next !== null) {
    return (
      <>
        <p className="path">{tool.files.join(', ')}</p>
        <pre tabIndex={0} className="removed">{before}</pre>
        <pre tabIndex={0} className="added">{next}</pre>
      </>
    );
  }
  const text = JSON.stringify(tool.input, null, 2);
  return text === '{}' || text === 'null' || text === undefined ? null : <pre tabIndex={0}>{text}</pre>;
}

interface ApprovalProps {
  tool: Tool;
  plan: Plan | undefined;
  noWayBack: string | undefined;
  onAnswer: (allow: boolean, reason?: string) => void;
}

/** Asks the user before a tool runs. */
export function Approval({ tool, plan, noWayBack, onAnswer }: ApprovalProps) {
  const [reason, setReason] = useState('');
  const isMcp = typeof tool.kind === 'object';
  const question = questionOf(tool);
  // What a person has to judge stays in sight. The words for a machine do not.
  const input = <Input tool={tool} />;
  return (
    <div className="approval" role="group" aria-label="Waiting for you">
      <strong>{question.title}</strong>
      <p>{question.text}</p>
      {noWayBack && <p className="bad">There is no way back from this: Tamra could not keep the project as it is now. {noWayBack}</p>}
      {isMcp && tool.name.endsWith('_apply_plan') && !plan && (
        <p className="bad">Tamra did not see what this plan changes. If you are not sure, deny it and ask for a new plan.</p>
      )}
      {plan ? (
        <PlanView plan={plan} input={tool.input} />
      ) : isMcp ? (
        <details>
          <summary>Details</summary>
          <p className="path">{tool.name}</p>
          {input}
        </details>
      ) : (
        input
      )}
      <input
        type="text"
        className="field"
        placeholder="If not, why? (optional)"
        aria-label="Reason for not allowing it"
        value={reason}
        onChange={(e) => setReason(e.target.value)}
      />
      <div className="buttons">
        <button type="button" className="button" onClick={() => onAnswer(false, reason || undefined)}>
          Deny
        </button>
        <button type="button" className="button main" onClick={() => onAnswer(true)}>
          {question.yes}
        </button>
      </div>
    </div>
  );
}
