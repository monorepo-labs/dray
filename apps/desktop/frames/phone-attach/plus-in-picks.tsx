import { PICKED } from "../_phone-attach/items";
import { Dock } from "../_phone-attach/parts";
import { Chat, PENDING } from "../_phone-attach/screens";

export const frame = { id: "TijCz", title: "1 Composer / A · Attach in the picks row", width: 402, height: 874, status: "final" };

export default function PlusInPicks() {
  return <Chat foot={<Dock by="picks" items={PICKED} text={PENDING} />} />;
}
