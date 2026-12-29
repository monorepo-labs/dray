import { REMINDERS } from "../_feed2/data";
import InAChat from "../_feed6/card";
import { questionOf } from "../_feed3/timeline";

export const frame = { id: "Cq4Sv", title: "A4 Question card in a chat, several answers", width: 1440, height: 900, of: "frame:feed/question-card-several" };

export default function Frame() {
  return (
    <InAChat
      asked="Send customers a reminder three days before an invoice is due."
      said="Reminders go out at 9 in the customer's own time zone. Some invoices probably shouldn't get one."
      question={questionOf(REMINDERS)!}
      begun={{ picked: ["Under $50"] }}
    />
  );
}
