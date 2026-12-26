import type { ReactNode } from "react";

import { CHECKOUT, CART, type Item, LOG, PICKED, SKETCH, SPEC, VIDEO } from "./items";
import {
  AttachMenu, BotBar, BotSaid, type By, Dock, Field, type Names, type Os, Phone, PhotoPicker, Sent, StartedTask, TaskBar, TextSheet, Transcript, Said, Viewer, Worked, Working,
} from "./parts";
import { ROLL } from "./pictures";

export const PENDING = "Still cut off on these two. Stack it like the sketch.";

/// The task every chat frame sits in. `foot` is its composer.
export function Chat({ os, foot, over }: { os?: Os; foot: ReactNode; over?: ReactNode }) {
  return (
    <Phone os={os}>
      <TaskBar os={os} />
      <Transcript>
        <Sent>The total is cut off on small phones.</Sent>
        <Worked>9 tool calls · 1 message</Worked>
        <Said>The price and the button share one row, and neither can shrink. Below 360 the price runs under the button.</Said>
        <Said>Fixed. The price now shrinks first, and the button keeps its width.</Said>
      </Transcript>
      {foot}
      {over}
    </Phone>
  );
}

export const Picked = ({ os, by }: { os?: Os; by?: By }) => <Chat os={os} foot={<Dock os={os} by={by} items={PICKED} text={PENDING} />} />;

export const Menu = ({ os, by }: { os?: Os; by?: By }) => <Chat os={os} foot={<Dock os={os} by={by} over={<AttachMenu os={os} by={by} paste />} />} />;

const BROKEN: Item[] = [
  { ...CHECKOUT, state: "uploading", progress: 62 },
  { ...CART, state: "failed" },
  { ...VIDEO, name: "IMG_2052.mov", state: "large", size: 248 },
  SKETCH,
];
export const States = ({ os, by }: { os?: Os; by?: By }) => <Chat os={os} foot={<Dock os={os} by={by} items={BROKEN} text={PENDING} off />} />;

export const Bot = ({ os, by }: { os?: Os; by?: By }) => (
  <Phone os={os}>
    <BotBar os={os} />
    <Transcript>
      <BotSaid>Morning. Two tasks finished overnight and both PRs are merged.</BotSaid>
      <Sent>Anything odd in the logs?</Sent>
      <BotSaid>Checkout timed out four times around 3 am. I can look into it.</BotSaid>
      <StartedTask title="Checkout timeouts" />
      <BotSaid>On it. Send me the log if you have one.</BotSaid>
    </Transcript>
    <Dock os={os} by={by} place="bot" items={[CHECKOUT, LOG]} text="Here it is, and what people saw." />
  </Phone>
);

export const NewTask = ({ os, by, names }: { os?: Os; by?: By; names?: Names }) => (
  <Phone os={os}>
    <Dock os={os} by={by} names={names} place="task" items={[CHECKOUT, CART, SKETCH]} text="The total is cut off on small phones. Stack the price over the button, like the sketch." />
  </Phone>
);

export const Typing = ({ os, by }: { os?: Os; by?: By }) => (
  <Chat os={os} foot={<Dock os={os} by={by} />} over={<TextSheet os={os} by={by} items={[CHECKOUT, CART]} text={PENDING} paste />} />
);

export const NoVoice = ({ os, by }: { os?: Os; by?: By }) => <Chat os={os} foot={<Field by={by} items={PICKED} text={PENDING} bottom={os === "android" ? "pb-11" : undefined} />} />;

export const Full = ({ os }: { os?: Os }) => (
  <Phone os={os}>
    <Viewer os={os} items={[CHECKOUT, CART, SKETCH]} at={0} />
  </Phone>
);

export const Queue = ({ os, by }: { os?: Os; by?: By }) => (
  <Phone os={os}>
    <TaskBar os={os} />
    <Transcript>
      <Said>Fixed. The price now shrinks first, and the button keeps its width.</Said>
      <Sent items={[CHECKOUT, CART, SKETCH, VIDEO, SPEC]}>{PENDING}</Sent>
      <Worked>4 tool calls</Worked>
      <Working>Working</Working>
      <Sent items={[CART, LOG]} queued>The cart has it too.</Sent>
    </Transcript>
    <Dock os={os} by={by} busy />
  </Phone>
);

const CAMERA_ROLL: Item[] = [VIDEO, SKETCH, CART, CHECKOUT, ...[...ROLL, ...ROLL].map((src, i) => ({ name: `IMG_${2042 - i}.jpg`, src, length: i === 3 || i === 9 ? "1:08" : undefined }))];
export const Picker = () => <Chat foot={<Dock />} over={<PhotoPicker roll={CAMERA_ROLL} picked={[CHECKOUT.name, CART.name, SKETCH.name, VIDEO.name]} />} />;

export const LONG: Names = { model: "Gemini 3.5 Pro Experimental Preview", effort: "Extra High", machine: "vps-frankfurt-build-runner-02", project: "customer-dashboard-monorepo" };
