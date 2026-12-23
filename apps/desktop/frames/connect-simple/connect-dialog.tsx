import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";

import { Assistants } from "./_assistants";
import { Address, ServersPage } from "./_parts";

export const frame = { id: "rJL5F", title: "Dialog · Connect an assistant", width: 1100, height: 680, status: "final" };

export default function ConnectDialog() {
  return (
    <ServersPage>
      <Assistants />
      <Dialog open>
        <DialogContent className="max-w-110 grid-cols-[minmax(0,1fr)]" onOpenAutoFocus={(e) => e.preventDefault()} aria-describedby={undefined}>
          <DialogHeader>
            <DialogTitle>Connect an assistant</DialogTitle>
          </DialogHeader>
          <div className="flex flex-col gap-2">
            <span className="text-ui text-muted-foreground">Custom connector</span>
            <Address url="https://mcp.drayhq.com/mcp" />
          </div>
          <div className="flex items-center justify-between">
            <span className="text-ui text-muted-foreground">Coding agent</span>
            <Button variant="secondary" size="sm">
              Copy prompt
            </Button>
          </div>
        </DialogContent>
      </Dialog>
    </ServersPage>
  );
}
