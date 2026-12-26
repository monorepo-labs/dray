import { LONG, NewTask } from "../_phone-attach/screens";

export const frame = { id: "rb6wi", title: "3 Composers / A · New Task, long names", width: 402, height: 874, status: "final" };

export default function NewTaskPicked() {
  return <NewTask by="picks" names={LONG} />;
}
