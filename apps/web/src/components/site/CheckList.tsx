/// A plan's list: a quiet tick before each line.
export function CheckList({ items, onBlue = false }: { items: string[]; onBlue?: boolean }) {
  return (
    <ul className="flex flex-col gap-3">
      {items.map((item) => (
        <li key={item} className={`flex items-start gap-2.5 text-sm leading-5 ${onBlue ? "text-white" : "text-site-soft"}`}>
          <Tick className={`mt-0.5 ${onBlue ? "text-white" : "text-site-label"}`} />
          {item}
        </li>
      ))}
    </ul>
  );
}

/// Paper's tick: shorter and heavier than lucide's Check.
export function Tick({ className = "" }: { className?: string }) {
  return (
    <svg aria-hidden viewBox="0 0 24 24" className={`size-4 shrink-0 ${className}`}>
      <path d="m5 12.5 4.5 4.5L19 7.5" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}
