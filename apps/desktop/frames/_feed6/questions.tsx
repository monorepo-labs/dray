// A question's answers as filled rows, one or several, in the Feed and in a chat.
import { useEffect, useRef, useState } from "react";
import { Check } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { cn } from "@/lib/utils";
import type { Question } from "@/types/events";

import type { Begun } from "../_feed3/questions";
import type { Size } from "./size";

/// What a post holds to read or pick from.
export const ROW = "flex h-auto w-full items-start justify-start gap-2.5 rounded-lg border border-transparent bg-muted/50 text-left text-sm font-normal whitespace-normal";
const PICK = cn(ROW, "shadow-none transition-colors hover:bg-muted active:translate-y-0! disabled:opacity-100");

/// With one to pick, a row answers at once. With several, rows tick and Answer
/// sends them. `keys` numbers the rows and lets a number do what a click does,
/// which only the card in a chat has.
export default function Questions({
  question,
  size,
  keys,
  begun,
  onAnswer,
}: {
  question: Question;
  size: Size;
  keys?: boolean;
  begun?: Begun;
  onAnswer: (answer: string) => void;
}) {
  const [picked, setPicked] = useState<string[]>(begun?.picked ?? []);
  const [text, setText] = useState(begun?.text ?? "");
  const box = useRef<HTMLTextAreaElement>(null);
  const many = question.multiSelect;
  const typed = text.trim();
  const all = [...question.options.map((o) => o.label).filter((l) => picked.includes(l)), ...(typed ? [typed] : [])];
  const send = () => all.length && onAnswer(all.join(", "));
  const pick = (label: string) =>
    many ? setPicked((on) => (on.includes(label) ? on.filter((l) => l !== label) : [...on, label])) : onAnswer(label);

  const press = useRef<(e: KeyboardEvent) => void>(undefined);
  press.current = (e) => {
    const el = e.target as HTMLElement;
    if (e.metaKey || e.ctrlKey || e.altKey || e.repeat || el.closest("input, textarea, [contenteditable]")) return;
    if (e.key === "Enter" && many && !el.closest("button")) return void send();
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

  const number = (i: number) => keys && <Kbd className="ml-auto bg-background/60">{i + 1}</Kbd>;
  return (
    <>
      <div className={cn("flex flex-col", size.rows)}>
        {question.options.map(({ label, description }, i) => {
          const on = picked.includes(label);
          return (
            <Button
              key={label}
              variant="secondary"
              role={many ? "checkbox" : undefined}
              aria-checked={many ? on : undefined}
              onClick={() => pick(label)}
              className={cn(PICK, size.row, on && "bg-muted")}
            >
              {many && <Tick on={on} />}
              <span className="min-w-0 flex-1">
                <span className="font-medium">{label}</span>
                {description && <span className="ml-2 text-muted-foreground">{description}</span>}
              </span>
              {number(i)}
            </Button>
          );
        })}
        {question.freeText && (
          <label className={cn(PICK, size.row, "cursor-text focus-within:bg-muted", typed && "bg-muted")}>
            {many && <Tick on={!!typed} />}
            <textarea
              ref={box}
              rows={1}
              value={text}
              placeholder="Something else…"
              aria-label="Another answer"
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") return box.current?.blur();
                if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
                e.preventDefault();
                send();
              }}
              className="max-h-40 min-w-0 flex-1 resize-none bg-transparent outline-none field-sizing-content placeholder:text-muted-foreground"
            />
            {!many && typed ? (
              <Button size="xs" onClick={send} className="-my-0.5 -mr-1.5 animate-in fade-in">
                Answer
              </Button>
            ) : (
              number(question.options.length)
            )}
          </label>
        )}
      </div>
      <div className="flex gap-1.5">
        {many && (
          <Button disabled={!all.length} onClick={send} className={cn("min-w-20", size.button)}>
            Answer
          </Button>
        )}
        <Button variant="ghost" onClick={() => onAnswer("Skipped")} className={cn("font-normal text-muted-foreground", size.button, size.skip)}>
          Skip
        </Button>
      </div>
    </>
  );
}

function Tick({ on }: { on: boolean }) {
  return (
    <span
      aria-hidden
      className={cn(
        "mt-0.5 flex size-4 shrink-0 items-center justify-center rounded-[5px] border border-foreground/25 transition-colors",
        on && "border-primary bg-primary text-primary-foreground",
      )}
    >
      {on && <Check strokeWidth={3} className="size-3!" />}
    </span>
  );
}
