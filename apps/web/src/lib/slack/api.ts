/// Slack's Web API, the few methods Dray calls.

const TIMEOUT_MS = 10_000;

/// Slack's own error code, or `unreachable`. Never the arguments, which hold
/// people's words: this is what a log may say of it.
export class SlackError extends Error {
  readonly code: string;
  /// Seconds Slack asked to wait, where it is a rate limit.
  readonly wait: number | null;
  constructor(code: string, wait: number | null = null) {
    super(code);
    this.name = "SlackError";
    this.code = code;
    this.wait = wait;
  }
}

/// These read a form alone, and miss a JSON body's arguments.
const FORM = new Set(["conversations.replies", "oauth.v2.access", "openid.connect.token"]);

/// What Slack answered, read field by field.
export type Answer = Record<string, any>;

export type Call = (method: string, args: Record<string, unknown>) => Promise<Answer>;

export function slackApi(site: string, token: string | null): Call {
  return async (method, args) => {
    const form = FORM.has(method);
    const fields = Object.entries(args).filter(([, v]) => v !== undefined);
    let said: Response;
    try {
      said = await fetch(`${site}/api/${method}`, {
        method: "POST",
        headers: {
          "content-type": form ? "application/x-www-form-urlencoded" : "application/json; charset=utf-8",
          ...(token ? { authorization: `Bearer ${token}` } : {}),
        },
        body: form ? new URLSearchParams(fields.map(([k, v]) => [k, String(v)])) : JSON.stringify(Object.fromEntries(fields)),
        signal: AbortSignal.timeout(TIMEOUT_MS),
      });
    } catch {
      throw new SlackError("unreachable");
    }
    if (said.status === 429) throw new SlackError("ratelimited", Number(said.headers.get("retry-after")) || 1);
    const answer = (await said.json().catch(() => null)) as Answer | null;
    if (!answer) throw new SlackError("unreachable");
    if (answer.ok !== true) throw new SlackError(typeof answer.error === "string" ? answer.error : "unknown");
    return answer;
  };
}
