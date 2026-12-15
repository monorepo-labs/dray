// A bot's face for the island, drawn by the app's own code: BotFace's resting
// drawing as an SVG string JavaScriptCore can hand back. Bundled by bundle.sh.
import { faceSvg } from "../../desktop/src/lib/botFaceSvg";
import type { BotAvatar } from "../../desktop/src/types/events";

(globalThis as any).botFace = (seed: string, avatar: BotAvatar | null, size: number) => faceSvg(seed, avatar, size);
