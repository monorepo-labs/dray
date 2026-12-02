/// A trimmed address the way a browser's `type="email"` field judges one, with
/// a dot required in the domain, or null. ASCII alone, since the SMTP adapter
/// refuses anything else and that refusal would read as a failed send.
/// Shared by the form and its route, so both refuse the same input.
export function readEmail(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const email = value.trim();
  if (email.length > 254) return null;
  return SHAPE.test(email) ? email : null;
}

const SHAPE =
  /^[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)+$/;
