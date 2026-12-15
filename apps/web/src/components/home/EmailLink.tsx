"use client";

import { type FormEvent, useId, useState } from "react";

import { readEmail } from "@/lib/email";
import { posthog } from "@/lib/posthog";

// The account pages' INPUT, rounded like the buttons, at 16px: iOS Safari
// zooms into any smaller field on focus.
const FIELD =
  "h-10 w-full rounded-[6px] border border-white/20 bg-transparent px-3 text-[16px] text-white outline-none placeholder:text-white/40 focus:border-white/60 disabled:opacity-60 light:border-black/15 light:text-[#0A0A0A] light:placeholder:text-black/40 light:focus:border-black/50";

// The hero's outline button, full width under the field.
const BUTTON =
  "inline-flex h-10 w-full cursor-pointer items-center justify-center rounded-[6px] border border-white/20 px-4 text-[14px] leading-5 font-medium text-white transition-colors hover:bg-white/10 disabled:opacity-60 light:border-black/15 light:text-[#0A0A0A] light:hover:bg-black/5";

// The hero's filled button, for where the form is the page's main ask.
const PRIMARY =
  "inline-flex h-10 w-full cursor-pointer items-center justify-center rounded-[6px] bg-white px-4 text-[14px] leading-5 font-medium text-[#0B0B0F] shadow-[inset_0_-1px_0_#4D4C4C,0_1px_2px_#00000040,0_10px_28px_-10px_#00000099] transition-opacity hover:opacity-90 disabled:opacity-60 light:bg-[#0A0A0A] light:text-white light:shadow-[inset_0_-1px_0_#000,0_1px_2px_#00000040]";

type State = "idle" | "sending" | "sent" | "invalid" | "slow" | "failed";

const STATUS: Partial<Record<State, string>> = {
  sent: "Sent. Check your inbox.",
  invalid: "Enter a valid email address.",
  slow: "Too many tries. Try again later.",
  failed: "Couldn't send it. Try again.",
};

/// A phone visitor's way to the desktop app: their address, and the
/// `/download` link mailed to it. The address goes to the route and nowhere
/// else — never to PostHog, never into a URL. `from` names its place, as the
/// download buttons' does; `onBlue` lightens the error for the closing band;
/// `primary` fills the button where the form leads a phone's page.
export function EmailLink({
  from,
  onBlue = false,
  primary = false,
  className = "",
}: {
  from: "hero" | "cta" | "downloads";
  onBlue?: boolean;
  primary?: boolean;
  className?: string;
}) {
  const [email, setEmail] = useState("");
  const [state, setState] = useState<State>("idle");
  const status = useId();

  async function submit(e: FormEvent) {
    e.preventDefault();
    const to = readEmail(email);
    if (!to) return setState("invalid");
    setState("sending");
    const res = await fetch("/api/download-link", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ email: to }),
    }).catch(() => null);
    if (res?.ok) {
      posthog.capture("download_link_requested", { page: location.pathname, from });
      setEmail("");
      return setState("sent");
    }
    setState(res?.status === 400 ? "invalid" : res?.status === 429 ? "slow" : "failed");
  }

  const message = STATUS[state];
  return (
    // POST with no named field, so a submit before hydration can't put the address in a URL.
    <form method="post" noValidate onSubmit={submit} className={className}>
      <div className="flex flex-col gap-3">
        <input
          type="email"
          inputMode="email"
          autoComplete="email"
          autoCapitalize="off"
          spellCheck={false}
          aria-label="Email"
          placeholder="you@example.com"
          aria-invalid={state === "invalid"}
          aria-describedby={status}
          value={email}
          onChange={(e) => {
            setEmail(e.target.value);
            if (state !== "sending") setState("idle");
          }}
          className={FIELD}
        />
        <button type="submit" disabled={state === "sending"} className={primary ? PRIMARY : BUTTON}>
          {state === "sending" ? "Sending…" : primary ? "Email me the download link" : "Email me the link"}
        </button>
      </div>
      <p
        id={status}
        aria-live="polite"
        className={`mt-2 text-[13px] leading-5 empty:mt-0 ${state === "sent" ? "text-white/70 light:text-black/60" : onBlue ? "text-[#FFC2BD]" : "text-[#FF5A4E]"}`}
      >
        {message}
      </p>
    </form>
  );
}
