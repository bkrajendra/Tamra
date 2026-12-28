import { Check, Copy } from 'lucide-react';
import { memo, useRef, useState, type ReactNode } from 'react';
import Markdown, { type Components } from 'react-markdown';
import remarkGfm from 'remark-gfm';

function Code({ children }: { children?: ReactNode }) {
  const block = useRef<HTMLPreElement>(null);
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    await navigator.clipboard.writeText(block.current?.textContent ?? '');
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1500);
  };
  return (
    <div className="code">
      <pre ref={block} tabIndex={0}>
        {children}
      </pre>
      <button type="button" className="icon" aria-label="Copy" title="Copy" onClick={() => void copy().catch(() => {})}>
        {copied ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
      </button>
    </div>
  );
}

const PARTS: Components = {
  pre: ({ children }) => <Code>{children}</Code>,
  // An address can carry what the agent has read, so nothing is fetched without a click.
  img: ({ alt, src }) => <span className="quiet-text">[picture: {alt || String(src ?? '')}]</span>,
  a: ({ href, children }) =>
    href && /^https?:\/\//.test(href) ? (
      <a href={href} title={href} target="_blank" rel="noopener noreferrer">
        {children}
      </a>
    ) : (
      <span>{children}</span>
    ),
};

/** What an agent wrote. HTML in it is shown as text or left out, never used. */
export const Answer = memo(function Answer({ text }: { text: string }) {
  return (
    <div className="answer">
      <Markdown remarkPlugins={[remarkGfm]} components={PARTS}>
        {text}
      </Markdown>
    </div>
  );
});
