type Person = { name: string; email?: string; image?: string | null };

/// A person's round mark: their picture, else their initial on a 20% disc.
/// `outline` is someone not in yet, an invite.
export function Avatar({ user, size = 24, outline = false }: { user: Person; size?: number; outline?: boolean }) {
  if (user.image)
    // Google's and GitHub's avatar hosts; next/image would need both allow-listed for nothing gained at this size.
    // eslint-disable-next-line @next/next/no-img-element
    return <img src={user.image} alt="" width={size} height={size} referrerPolicy="no-referrer" className="shrink-0 rounded-full" />;
  return (
    <span
      aria-hidden
      style={{ width: size, height: size, fontSize: size >= 32 ? 13 : 11 }}
      className={`flex shrink-0 items-center justify-center rounded-full leading-4 font-medium ${
        outline ? "text-site-muted shadow-[inset_0_0_0_1px_var(--site-line)]" : "bg-site-raised text-site-text"
      }`}
    >
      {(user.name || user.email || "?").slice(0, 1).toUpperCase()}
    </span>
  );
}

// An org's square takes one of these, picked by its id so it never changes.
const ORG_COLOURS = ["#FFE14D", "#8C8AFF", "#FFFFFF", "#3DD68C", "#FF9F6B", "#7DD3FC"];

/// An org's square mark: its first letter on a colour of its own.
export function OrgMark({ org }: { org: { id: string; slug: string } }) {
  let hash = 0;
  for (const c of org.id) hash = (hash * 31 + c.charCodeAt(0)) >>> 0;
  return (
    <span
      aria-hidden
      style={{ background: ORG_COLOURS[hash % ORG_COLOURS.length] }}
      className="flex size-6 shrink-0 items-center justify-center rounded-md text-xs leading-4 font-semibold text-[#0B0B0F] shadow-[inset_0_0_0_1px_#0000001a]"
    >
      {org.slug.slice(0, 1).toUpperCase()}
    </span>
  );
}
