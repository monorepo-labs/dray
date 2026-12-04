"use client";

import { useState } from "react";

import { slugify, slugProblem } from "@/lib/slug";

import { ERROR, INPUT, LABEL, PRIMARY } from "./styles";

/// Name and URL slug for New org. The slug follows the name until the reader
/// edits it themselves.
export function OrgForm({
  submitLabel,
  onSubmit,
}: {
  submitLabel: string;
  onSubmit: (org: { name: string; slug: string }) => Promise<string | null>;
}) {
  const [name, setName] = useState("");
  const [slug, setSlug] = useState("");
  const [slugTouched, setSlugTouched] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const problem = orgProblem(name, slug);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (problem) return setError(problem);
    setBusy(true);
    setError(await onSubmit({ name: name.trim(), slug }));
    setBusy(false);
  };

  return (
    <form onSubmit={submit} className="flex flex-col gap-5">
      <label className="flex flex-col gap-2">
        <span className={LABEL}>Name</span>
        <input
          value={name}
          maxLength={80}
          onChange={(e) => {
            setName(e.target.value);
            if (!slugTouched) setSlug(slugify(e.target.value));
          }}
          className={INPUT}
        />
      </label>
      <label className="flex flex-col gap-2">
        <span className={LABEL}>Address</span>
        <AddressInput
          value={slug}
          onChange={(v) => {
            setSlugTouched(true);
            setSlug(v);
          }}
        />
      </label>
      {error && <p className={ERROR}>{error}</p>}
      <div>
        <button type="submit" disabled={busy} className={PRIMARY}>
          {submitLabel}
        </button>
      </div>
    </form>
  );
}

/// What's wrong with a name and slug, or null.
export function orgProblem(name: string, slug: string): string | null {
  return !name.trim() ? "An org needs a name." : slugProblem(slug);
}

/// The org's address: `drayhq.com/app/` in grey, then the editable slug, in
/// one field.
export function AddressInput({
  value,
  onChange,
  disabled = false,
}: {
  value: string;
  onChange: (slug: string) => void;
  disabled?: boolean;
}) {
  return (
    <span className={`flex items-center has-focus:border-site-muted ${INPUT} has-disabled:opacity-60`}>
      <span className="shrink-0 text-site-muted">drayhq.com/app/</span>
      <input
        value={value}
        disabled={disabled}
        maxLength={40}
        aria-label="Address"
        onChange={(e) => onChange(e.target.value.toLowerCase())}
        className="h-full min-w-0 flex-1 bg-transparent outline-none"
      />
    </span>
  );
}
