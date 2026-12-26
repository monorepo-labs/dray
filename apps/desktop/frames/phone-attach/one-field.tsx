import { PICKED } from "../_phone-attach/items";
import { Field } from "../_phone-attach/parts";
import { Chat, PENDING } from "../_phone-attach/screens";

export const frame = { id: "uND9j", title: "1 Composer / C · One field, orb inside", width: 402, height: 874 };

export default function OneField() {
  return <Chat foot={<Field voice items={PICKED} text={PENDING} />} />;
}
