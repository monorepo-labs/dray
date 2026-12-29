import WhatsNewCard from "@/components/WhatsNewCard";
import { TooltipProvider } from "@/components/ui/tooltip";

import stack from "../_whats-new-feed/pictures/post-stack.png";
import card from "../_whats-new-feed/pictures/post-card.png";

export const frame = { id: "e4sy9", title: "D and E on the small card", width: 600, height: 360 };

// The corner card pins itself to its nearest transformed box, so each gets one.
export default function Frame() {
  return (
    <TooltipProvider>
      <div className="flex h-[360px] gap-4 bg-background p-6">
        {[card, stack].map((url) => (
          <div key={url} className="relative w-[264px] translate-x-0">
            <WhatsNewCard
              release={{
                version: "0.54.0",
                date: null,
                notify: true,
                beta: false,
                sections: [{ kind: "new", items: [{ title: "Feed: everything that needs you, in one place", body: "", media: [{ kind: "image", url, alt: "Feed" }], highlight: null }] }],
              }}
              onDismiss={() => {}}
              onView={() => {}}
            />
          </div>
        ))}
      </div>
    </TooltipProvider>
  );
}
