import { clearAttachments, readAttachments, restoreAttachments } from "@/hooks/useAttachments";
import { readDraft, writeDraft } from "@/hooks/useDraft";
import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { wakeIfAsleep } from "@/lib/boat";
import { botSession, refreshBots } from "@/lib/bots";
import { invokeNewer, isUnknownCommand } from "@/lib/serverUpdate";
import { invoke, listen, LOCAL, type ServerId } from "@/lib/transport";
import type { Attachment, Bot, BotExport, BotLeft, SessionIndexItem } from "@/types/events";

/// Moving a bot between servers, in the steps `bots/transfer.rs` lists. Noted
/// before the first of them, so a move this app did not see through — it quit,
/// or a link dropped — is finished or undone once both servers answer (#2491).
/// `chat` is the bot's session on `from`, whose unsent message goes along.
type Move = { id: string; bot: string; from: ServerId; to: ServerId; chat?: string };

const KEY = "dray.botMoves";
const noted = () => readLocalStorage<Move[]>(KEY, []);
const note = (m: Move) => writeLocalStorage(KEY, [...noted(), m]);
const forget = (m: Move) => writeLocalStorage(KEY, noted().filter((n) => n.id !== m.id));

/// The old server lets go of a bot nobody says is still moving after 5 minutes.
const BEAT = 30_000;

const running = new Map<string, Promise<unknown>>();

/// What was half written to a bot given up, by move, until its copy is listed.
const lifted = new Map<string, { text: string; attachments: Attachment[] }>();

/// Runs `job` once whatever else this app is doing with `m` is over.
function alone<T>(m: Move, job: () => Promise<T>): Promise<T> {
  const next = (running.get(m.id) ?? Promise.resolve()).then(job);
  const done = next.then(
    () => {},
    () => {},
  );
  running.set(m.id, done);
  void done.then(() => {
    if (running.get(m.id) === done) running.delete(m.id);
  });
  return next;
}

/// A server from before moves could be undone holds nothing of this one.
const drop = (m: Move, server: ServerId) =>
  invoke<BotLeft | null>("drop_bot_move", { moveId: m.id }, server).catch((e) => {
    if (isUnknownCommand(e)) return null;
    throw e;
  });

/// Ends `m` the way its old server says it went: finished where that one gave
/// the bot up, else undone. Answers the bot on its new server, null where it
/// stays. Rejects while the answer can't be had, or the finish can't be made.
async function end(m: Move): Promise<Bot | null> {
  await wakeIfAsleep(m.from);
  const left = await drop(m, m.from);
  let made: Bot | null = null;
  if (left) {
    liftDraft(m);
    await wakeIfAsleep(m.to);
    made = await invoke<Bot>("finish_bot_move", { moveId: m.id }, m.to);
    // Still noted where its link dropped again, so the next connect carries it.
    await landDraft(m, made).then(
      () => forget(m),
      () => {},
    );
  } else {
    // The bot is back whether or not the copy can be thrown away yet.
    await drop(m, m.to).then(
      () => forget(m),
      () => {},
    );
  }
  await Promise.all([refreshBots(m.from), refreshBots(m.to)]);
  return made;
}

const settle = (m: Move) => alone(m, async () => (noted().some((n) => n.id === m.id) ? end(m) : null));

/// Ends every move left open, now and as each server connects.
export function watchBotMoves(): () => void {
  const all = (server?: ServerId) => {
    for (const m of noted()) if (!server || m.from === server || m.to === server) void settle(m).catch(() => {});
  };
  all();
  const connects = listen("live_state", ({ server }) => all(server));
  return () => void connects.then((off) => off());
}

/// Moves `bot` from its server to `to`, and answers it there. The old one is
/// deleted, or kept without its routines where a task or an answer is still
/// coming back to it. A message half written to it goes along.
export async function moveBot(bot: Bot, from: ServerId, to: ServerId): Promise<Bot> {
  for (const m of noted().filter((n) => n.bot === bot.id && n.from === from)) {
    const made = await settle(m);
    if (made) return made;
  }
  // Both ends do work, so a sleeping cloud machine on either is woken first.
  await Promise.all([wakeIfAsleep(from), wakeIfAsleep(to)]);
  const chat = await chatOn(from, bot).catch(() => undefined);
  const m: Move = { id: crypto.randomUUID(), bot: bot.id, from, to, chat };
  note(m);
  return alone(m, async () => {
    const beat = setInterval(() => void invoke("keep_bot_move", { moveId: m.id }, from).catch(() => {}), BEAT);
    let failure: unknown;
    let gone = false;
    try {
      const packed = await invokeNewer<BotExport>("begin_bot_move", { id: bot.id, moveId: m.id }, from);
      const path = await invoke<string>("carry_bot", { from, to, path: packed.path }, LOCAL);
      await invokeNewer("receive_bot_move", { moveId: m.id, path }, to);
      gone = true;
      await invoke("leave_bot_move", { moveId: m.id }, from);
    } catch (e) {
      failure = e;
    } finally {
      clearInterval(beat);
    }
    // Asked even where a step failed: its answer may be all that was lost.
    const made = await end(m).catch((e) => {
      throw gone ? `${bot.name} is still moving: ${e}` : failure;
    });
    if (!made) throw failure;
    return made;
  });
}

/// The session of `bot`'s chat on `server`, read from the server itself: this
/// app's index hears of a moved chat on its own time.
async function chatOn(server: ServerId, bot: Bot): Promise<string | undefined> {
  const items = await invoke<SessionIndexItem[]>("list_session_index_items", { archived: false }, server);
  return botSession(items, bot)?.sessionId;
}

/// Takes what is half written to the old chat, once: a bot kept for its tasks
/// can be written to again before the copy is listed, and that stays with it.
function liftDraft({ id, chat }: Move) {
  if (!chat || lifted.has(id)) return;
  lifted.set(id, { text: readDraft(chat), attachments: readAttachments(chat) });
  writeDraft(chat, "");
  clearAttachments(chat);
}

/// Puts it in the new chat, ahead of anything already written there.
async function landDraft({ id, to }: Move, bot: Bot) {
  const draft = lifted.get(id);
  if (draft && (draft.text || draft.attachments.length)) {
    const there = await chatOn(to, bot);
    if (there) {
      writeDraft(there, [draft.text, readDraft(there)].filter(Boolean).join("\n\n"));
      restoreAttachments(there, draft.attachments);
    }
  }
  lifted.delete(id);
}
