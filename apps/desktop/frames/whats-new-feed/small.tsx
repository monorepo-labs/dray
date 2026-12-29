import WhatsNewCard from "@/components/WhatsNewCard";
import { TooltipProvider } from "@/components/ui/tooltip";

import everyKind from "../_whats-new-feed/pictures/every-kind.png";
import onePlace from "../_whats-new-feed/pictures/one-place.png";
import onePost from "../_whats-new-feed/pictures/one-post.png";

export const frame = { id: "7e8VQ", title: "A, B and C on the small card", width: 880, height: 360 };

// The corner card pins itself to its nearest transformed box, so each gets one.
export default function Frame() {
  return (
    <TooltipProvider>
      <div className="flex h-[360px] gap-4 bg-background p-6">
        {[onePost, everyKind, onePlace].map((url) => (
          <div key={url} className="relative w-[264px] translate-x-0">
            <WhatsNewCard
              release={{
                version: "0.54.0",
                date: null,
                notify: true,
                beta: false,
                sections: [{ kind: "new", items: [{ title: "Feed", body: "", media: [{ kind: "image", url, alt: "Feed" }], highlight: null }] }],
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
