import { LONG, NewTask } from "../_phone-attach/screens";

export const frame = { id: "iG8bf", title: "Android 3 / A · New Task, long names", width: 412, height: 915, status: "final" };

export default function AndroidNewTask() {
  return <NewTask os="android" by="picks" names={LONG} />;
}
