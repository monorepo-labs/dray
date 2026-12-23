import { Snowflake } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

import SettingRow from "@/components/settings/SettingRow";
import { Switch } from "@/components/ui/switch";

/// Holiday mode's row in the real Settings, under Mode and Zoom in Appearance.
export default function HolidaySwitch({ open, on, onChange }: { open: boolean; on: boolean; onChange: (on: boolean) => void }) {
  const [row, setRow] = useState<HTMLElement | null>(null);
  const opened = useRef(!open);

  useEffect(() => {
    const id = setInterval(() => {
      if (!opened.current) {
        // Settings opens on its first group, so on to Appearance from there.
        const look = Array.from(document.querySelectorAll<HTMLButtonElement>('[aria-label="Settings"] [role="tab"]')).find((t) => t.textContent === "Appearance");
        if (look) {
          opened.current = true;
          look.click();
        } else document.querySelector<HTMLButtonElement>('button[aria-label="Settings"]')?.click();
      }
      const zoom = Array.from(document.querySelectorAll('[role="tabpanel"] label')).find((l) => l.textContent === "Zoom");
      const card = zoom?.closest(".rounded-xl");
      let slot = card?.querySelector<HTMLElement>(":scope > [data-holiday]") ?? null;
      if (card && !slot) {
        slot = document.createElement("div");
        slot.dataset.holiday = "";
        card.append(slot);
      }
      setRow(slot);
    }, 80);
    return () => clearInterval(id);
  }, []);

  if (!row) return null;
  return createPortal(
    <SettingRow id="holiday-mode" icon={<Snowflake />} label="Holiday mode">
      <Switch id="holiday-mode" checked={on} onCheckedChange={onChange} />
    </SettingRow>,
    row,
  );
}
