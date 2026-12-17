// Checks the harness alone: a session created, a turn run and closed by the
// fake, a prompt queued behind a running turn and flushed at its end.
// `bun sessions/smoke.ts`
import { Serve, sendArgs } from "./lib/serve.ts";

const s = new Serve();
try {
  await s.start();
  await s.call("add_project", { path: s.project });
  const sid = crypto.randomUUID();
  const first = await s.call("send_msg", sendArgs(sid, s.project, "P1 hello", true));
  await s.settle();
  console.log("created:", !!first?.snapshot, "fake:", s.fakeState(sid));
  const second = await s.call("send_msg", sendArgs(sid, s.project, "P2 while busy", false));
  await s.settle();
  console.log("queued:", second?.queued?.text);
  s.ctl(sid, "result");
  await s.settle();
  console.log("fake after result:", s.fakeState(sid));
  s.ctl(sid, "result");
  await s.settle();
  console.log("stdin users:", s.stdinLines(sid).filter((l) => l.type === "user").map((l) => JSON.stringify(l.message.content).slice(0, 80)));
  console.log("log kinds:", s.sessionLog(sid).map((e) => e.payload?.type ?? e.type).join(","));
  console.log("status events:", s.events("session_status").map((p) => p.status).join(","));
  console.log("queue events:", s.events("queue_changed").map((p) => p.queued.length).join(","));
} finally {
  if (process.env.TEAR_KEEP) console.log("kept", s.root);
  s.close();
}
