/// Antigravity's arch in Google's four colours, as one gradient — the app's
/// `AgentIcon` draws it the same way. Copied rather than imported: the site
/// shares the app's design language and none of its code.
///
/// The gradient's id is fixed, so two of these on one page share one gradient,
/// which is harmless since both are the same.
export function AntigravityGlyph({ className }: { className?: string }) {
  return (
    <svg viewBox="11.8 13 88 88" xmlns="http://www.w3.org/2000/svg" aria-hidden="true" className={className}>
      <defs>
        <linearGradient id="agy-brand" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#00B95C" />
          <stop offset="0.35" stopColor="#FBBC04" />
          <stop offset="0.6" stopColor="#FC413D" />
          <stop offset="0.85" stopColor="#3186FF" />
        </linearGradient>
      </defs>
      <path
        fill="url(#agy-brand)"
        d="M89.6992 93.695C94.3659 97.195 101.366 94.8617 94.9492 88.445C75.6992 69.7783 79.7825 18.445 55.8659 18.445C31.9492 18.445 36.0325 69.7783 16.7825 88.445C9.78251 95.445 17.3658 97.195 22.0325 93.695C40.1159 81.445 38.9492 59.8617 55.8659 59.8617C72.7825 59.8617 71.6159 81.445 89.6992 93.695Z"
      />
    </svg>
  );
}
