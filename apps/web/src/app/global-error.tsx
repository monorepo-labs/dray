"use client";

import { ErrorScreen } from "@/components/ErrorScreen";

import "./globals.css";

/// Stands in for the root layout when it threw, so it brings its own document
/// and styles, and no fonts: the layout is what loads them.
export default function GlobalError({ error, retry }: { error: unknown; retry: () => void }) {
  return (
    <html lang="en" data-theme="dark">
      <body>
        <title>Something went wrong - Dray</title>
        <ErrorScreen boundary="global" error={error} retry={retry} />
      </body>
    </html>
  );
}
