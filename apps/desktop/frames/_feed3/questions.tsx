// A question's answers as filled rows, the same whether one or several can be
// picked, and the same in the Feed and in a chat.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Check } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { cn } from "@/lib/utils";
import type { Question } from "@/types/events";

import { ROW } from "./row";

const OPTION = cn(ROW, "gap-2 shadow-none transition-colors hover:bg-muted active:translate-y-0! disabled:opacity-100");

export type Begun = { picked?: string[]; text?: string };

/// With one to pick, a row answers at once. With several, rows tick and Answer
/// sends them. `keys` numbers the rows and lets a number do what a click does.
export default function Questions({
  question,
  onAnswer,
  keys,
  begun,
  className,
}: {
  question: Question;
  onAnswer: (answer: string) => void;
  keys?: boolean;
  begun?: Begun;
  className?: string;
}) {
  const [picked, setPicked] = useState<string[]>(begun?.picked ?? []);
  const [text, setText] = useState(begun?.text ?? "");
  const [sent, setSent] = useState(false);
  const box = useRef<HTMLTextAreaElement>(null);
  const many = question.multiSelect;
  const typed = text.trim();
  const ready = picked.length > 0 || !!typed;

  const answer = (value: string) => {
    if (sent) return;
    setSent(true);
    onAnswer(value);
  };
  const send = () => {
    const labels = question.options.map((o) => o.label).filter((l) => picked.includes(l));
    if (ready) answer([...labels, ...(typed ? [typed] : [])].join(", "));
  };
  const pick = (label: string) => {
    if (sent) return;
    if (many) return setPicked((all) => (all.includes(label) ? all.filter((l) => l !== label) : [...all, label]));
    setPicked([label]);
    answer(label);
  };

  const press = useRef<(e: KeyboardEvent) => void>(undefined);
  press.current = (e) => {
    const el = e.target as HTMLElement;
    if (sent || e.metaKey || e.ctrlKey || e.altKey || e.repeat || el.closest("input, textarea, [contenteditable]")) return;
    if (e.key === "Enter" && many && !el.closest("button")) return send();
    const at = Number(e.key) - 1;
    if (question.options[at]) pick(question.options[at].label);
    else if (question.freeText && at === question.options.length) box.current?.focus();
    else return;
    e.preventDefault();
  };
  useEffect(() => {
    if (!keys) return;
    const on = (e: KeyboardEvent) => press.current?.(e);
    window.addEventListener("keydown", on);
    return () => window.removeEventListener("keydown", on);
  }, [keys]);

  const number = (i: number) => keys && <Kbd className="-my-px ml-auto bg-background/60">{i + 1}</Kbd>;
  return (
    <div className={cn("flex flex-col gap-1", className)}>
      {question.options.map(({ label, description, preview }, i) => {
        const on = picked.includes(label);
        return (
          <Button
            key={label}
            size="sm"
            variant="secondary"
            role={many ? "checkbox" : undefined}
            aria-checked={many ? on : undefined}
            disabled={sent}
            onClick={() => pick(label)}
            className={cn(OPTION, on && "bg-muted")}
          >
            {many && <Tick on={on} />}
            <span className="min-w-0 flex-1">
              <span className="font-medium">{label}</span>
              {description && <span className="ml-2 text-muted-foreground">{description}</span>}
              {preview && <span className="mt-1.5 block overflow-x-auto font-mono text-xs whitespace-pre text-muted-foreground">{preview}</span>}
            </span>
            {number(i)}
          </Button>
        );
      })}
      {question.freeText && (
        // Drawn as an option: it answers, which the reply under it does not.
        <label className={cn(OPTION, "cursor-text focus-within:bg-muted", typed && "bg-muted")}>
          {many && <Tick on={!!typed} />}
          <textarea
            ref={box}
            rows={1}
            value={text}
            disabled={sent}
            placeholder="Something else…"
            aria-label="Another answer"
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") return box.current?.blur();
              if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
              e.preventDefault();
              send();
            }}
            className="max-h-40 min-w-0 flex-1 resize-none bg-transparent leading-[18px] outline-none field-sizing-content placeholder:text-muted-foreground"
          />
          {!many && typed ? (
            <Button size="xs" disabled={sent} onClick={send} className="-my-[3px] -mr-2 animate-in fade-in">
              Answer
            </Button>
          ) : (
            number(question.options.length)
          )}
        </label>
      )}
      <Foot>
        {many && (
          <Button size="sm" disabled={sent || !ready} onClick={send} className="min-w-20">
            Answer
          </Button>
        )}
        <Button size="sm" variant="ghost" disabled={sent} onClick={() => answer("Skipped")} className="font-normal text-muted-foreground">
          Skip
        </Button>
      </Foot>
    </div>
  );
}

const Foot = ({ children }: { children: ReactNode }) => <div className="mt-0.5 flex gap-1.5">{children}</div>;

function Tick({ on }: { on: boolean }) {
  return (
    <span
      aria-hidden
      className={cn(
        "mt-px flex size-4 shrink-0 items-center justify-center rounded-[5px] border border-foreground/25 transition-colors",
        on && "border-primary bg-primary text-primary-foreground",
      )}
    >
      {on && <Check strokeWidth={3} className="size-3!" />}
    </span>
  );
}
