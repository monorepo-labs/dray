import * as React from "react"

import { cn } from "@/lib/utils"

/// The box alone, for a control that wants to look like an input while holding
/// more than one thing — a number with its unit beside it, say.
const inputClassName =
  "h-8 w-full min-w-0 rounded-lg border border-input bg-transparent px-2.5 py-1 text-base transition-colors outline-none file:inline-flex file:h-6 file:border-0 file:bg-transparent file:text-sm file:font-medium file:text-foreground placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:pointer-events-none disabled:cursor-not-allowed disabled:bg-input/50 disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 md:text-sm dark:bg-input/30 dark:disabled:bg-input/80 dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40"

/// `busy` holds the field while what it says is sent: drawn as disabled is, but
/// read-only, since a disabled field drops focus.
function Input({ className, type, busy, readOnly, ...props }: React.ComponentProps<"input"> & { busy?: boolean }) {
  return (
    <input
      type={type}
      data-slot="input"
      readOnly={busy || readOnly}
      aria-busy={busy || undefined}
      className={cn(inputClassName, busy && "cursor-not-allowed bg-input/50 opacity-50 dark:bg-input/80", className)}
      {...props}
    />
  )
}

export { Input, inputClassName }
