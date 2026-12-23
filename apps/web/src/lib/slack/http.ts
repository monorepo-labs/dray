import type { Answer } from "./api.ts";
import { type SlackApp, quiet } from "./app.ts";
import { signedBySlack } from "./signature.ts";

/// The two addresses Slack posts to, over plain requests so a test can call
/// them. `later` keeps work going after the answer, as Next's `after` does.

/// Slack gives up at three seconds and sends the message again.
const ANSWER_WITHIN_MS = 2_000;
const MAX_BODY = 1_000_000;

export type Later = (work: () => Promise<unknown>) => void;

export type Door = { app: SlackApp; signingSecret: string; answerWithin?: number };

async function signedBody(req: Request, door: Door): Promise<string | null> {
  const body = await req.text();
  return body.length <= MAX_BODY && signedBySlack(door.signingSecret, req.headers, body) ? body : null;
}

/// Answers once the work is done or two seconds are up. A failure inside them
/// is a 503, which has Slack send it again; each machine takes a message once.
async function answer(door: Door, what: string, work: Promise<void>, later: Later): Promise<Response> {
  const done = work.then(
    () => true,
    (e) => {
      quiet(what)(e);
      return false;
    },
  );
  later(() => done);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const slow = new Promise<true>((r) => (timer = setTimeout(() => r(true), door.answerWithin ?? ANSWER_WITHIN_MS)));
  const fine = await Promise.race([done, slow]);
  clearTimeout(timer);
  // Empty, or a sent form stays open with an error on it.
  return new Response(null, { status: fine ? 200 : 503 });
}

const refused = () => new Response(null, { status: 401 });

export async function slackEvents(req: Request, door: Door, later: Later): Promise<Response> {
  const body = await signedBody(req, door);
  if (body === null) return refused();
  const said = parse(body);
  if (!said) return new Response(null, { status: 400 });
  if (said.type === "url_verification") return Response.json({ challenge: String(said.challenge ?? "") });
  return answer(door, "event", door.app.event(said), later);
}

export async function slackInteractions(req: Request, door: Door, later: Later): Promise<Response> {
  const body = await signedBody(req, door);
  if (body === null) return refused();
  const said = parse(new URLSearchParams(body).get("payload") ?? "");
  if (!said) return new Response(null, { status: 400 });
  return answer(door, "interaction", door.app.interaction(said), later);
}

function parse(body: string): Answer | null {
  try {
    const said = JSON.parse(body);
    return said && typeof said === "object" ? said : null;
  } catch {
    return null;
  }
}
