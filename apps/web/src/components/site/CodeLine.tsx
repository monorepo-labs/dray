"use client";

import { useRef, useState } from "react";

/// One shell command with a Copy that says when it worked. Scrolls rather
/// than wraps, since a command broken over two lines reads as two commands.
export function CodeLine({ line }: { line: string }) {
  const [copied, setCopied] = useState(false);
  const text = useRef<HTMLSpanElement>(null);

  const copy = () =>
    void navigator.clipboard.writeText(line).then(
      () => {
        setCopied(true);
        setTimeout(() => setCopied(false), 1500);
      },
      // Clipboard refused: select the line so ⌘C takes it instead.
      () => text.current && window.getSelection()?.selectAllChildren(text.current),
    );

  return (
    <div className="flex h-10 items-center gap-3 rounded-md bg-site-page pr-2 pl-3 shadow-[inset_0_0_0_1px_var(--site-line)]">
      <code className="min-w-0 flex-1 overflow-x-auto font-mono text-xs leading-4 whitespace-nowrap text-site-soft [scrollbar-width:none]">
        <span className="text-site-muted select-none">$ </span>
        <span ref={text}>{line}</span>
      </code>
      <button
        type="button"
        onClick={copy}
        className="h-7 shrink-0 cursor-pointer rounded-md px-2 text-[13px] leading-4 font-medium text-site-muted transition-colors hover:bg-site-surface hover:text-site-text"
      >
        <span aria-live="polite">{copied ? "Copied" : "Copy"}</span>
      </button>
    </div>
  );
}
