// The real What's New page, holding one take's captured picture.
import WhatsNewPage from "@/components/WhatsNewPage";
import { TooltipProvider } from "@/components/ui/tooltip";

import "./page.css";

export const LINE = "Everything that needs you, in one place.";

export default function Page({ picture, title = "Feed", action }: { picture: string; title?: string; action?: string }) {
  return (
    <TooltipProvider>
      <div className="h-[900px] w-[1440px]" />
      <WhatsNewPage
        highlights={[
          {
            version: "0.54.0",
            item: {
              title,
              body: LINE,
              media: [{ kind: "image", url: picture, alt: LINE }],
              highlight: { apps: ["desktop"], action: action ? { label: action, target: "settings/labs" } : null },
            },
          },
        ]}
        actionFor={() => () => {}}
        onClose={() => {}}
      />
    </TooltipProvider>
  );
}
