/// Preloaded into `next dev` by `nextDev`: a request carrying `x-test-now` is
/// served with `Date` starting there, and every other keeps the real clock.
/// Postgres's own `now()` never moves.
import { AsyncLocalStorage } from "node:async_hooks";
import { Server } from "node:http";

const RealDate = Date;
const realNow = Date.now;
const skew = new AsyncLocalStorage();
const now = () => realNow() + (skew.getStore() ?? 0);

RealDate.now = now;
globalThis.Date = new Proxy(RealDate, {
  construct: (target, args, newTarget) => Reflect.construct(target, args.length ? args : [now()], newTarget),
  apply: () => new RealDate(now()).toString(),
});

const emit = Server.prototype.emit;
Server.prototype.emit = function (event, ...args) {
  const at = event === "request" && args[0].headers["x-test-now"];
  if (!at) return emit.call(this, event, ...args);
  return skew.run(RealDate.parse(at) - realNow(), () => emit.call(this, event, ...args));
};
