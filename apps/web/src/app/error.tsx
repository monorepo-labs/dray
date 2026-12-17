"use client";

import { ErrorScreen } from "@/components/ErrorScreen";

export default function Error({ error, retry }: { error: unknown; retry: () => void }) {
  return <ErrorScreen boundary="route" error={error} retry={retry} />;
}
