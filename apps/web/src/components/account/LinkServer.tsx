"use client";

import { Plus } from "lucide-react";

import { CodeLine } from "@/components/site/CodeLine";
import { Dropdown } from "@/components/site/Dropdown";
import { LABEL, PRIMARY } from "@/components/site/ui";
import { INSTALL_LINE } from "@/lib/links";

/// Link a server: a server links itself, by running `dray login` there, so
/// the button shows the two commands rather than doing anything here.
export function LinkServer() {
  return (
    <Dropdown
      label="Link a server"
      align="right"
      keepOpen
      className={PRIMARY}
      panelClassName="w-[400px] max-w-[calc(100vw-40px)] gap-3! p-4!"
      trigger={
        <>
          <Plus aria-hidden size={16} strokeWidth={2} />
          Link a server
        </>
      }
    >
      <p className={LABEL}>Install</p>
      <CodeLine line={INSTALL_LINE} />
      <p className={`mt-1 ${LABEL}`}>Link</p>
      <CodeLine line="dray login" />
    </Dropdown>
  );
}
