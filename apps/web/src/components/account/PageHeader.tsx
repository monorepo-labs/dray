import { TITLE } from "@/components/site/ui";

/// A web app page's heading, 48 tall, with its one action on the right.
export function PageHeader({ title, children }: { title: string; children?: React.ReactNode }) {
  return (
    <div className="flex min-h-12 flex-wrap items-center justify-between gap-4">
      <h1 className={TITLE}>{title}</h1>
      {children && <div className="flex items-center gap-3">{children}</div>}
    </div>
  );
}

/// A section's heading inside a page: Organization, Machines, and so on.
export function SectionTitle({ children }: { children: React.ReactNode }) {
  return <h2 className="text-xl leading-7 tracking-[-0.02em]">{children}</h2>;
}
