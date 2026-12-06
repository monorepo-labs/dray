import type { Via } from "./account";
import { signedIn } from "./connection-routes";
import { GitHubError } from "./github-app";
import { RepoRefused } from "./github";
import { ProviderError } from "./provider";
import { vaultConfigured } from "./vault";

type Params = { org?: string; owner?: string; repo?: string; login?: string; from?: string };
type Ctx = { params: Promise<Params> };

const error = (status: number, error: string, message?: string) =>
  Response.json(message ? { error, message } : { error }, { status });

/// Wraps a Settings › Cloud route: 404 while the vault has no key, since a
/// project's env is sealed with it; 401 signed out; a refusal turned into its
/// answer. Any other failure is logged by name alone: a JSON parse error's
/// message quotes its input, which here can be an opened env value.
/// `via` is where the call came from, for the log; `from` a list's offset.
export function accountRoute(
  handler: (req: Request, userId: string, p: { org: string; slug: string; login: string; from: string; via: Via }) => Promise<unknown>,
) {
  return async (req: Request, ctx: Ctx): Promise<Response> => {
    if (!vaultConfigured()) return new Response(null, { status: 404 });
    const caller = await signedIn(req);
    if (!caller) return error(401, "unauthorized");
    const params = (await ctx?.params) ?? {};
    try {
      const out = await handler(req, caller.userId, {
        org: params.org ?? "",
        slug: `${params.owner}/${params.repo}`,
        login: params.login ?? "",
        from: params.from ?? "",
        via: caller.via,
      });
      return Response.json(out);
    } catch (e) {
      if (e instanceof ProviderError) return error(e.status, e.code, e.message);
      if (e instanceof RepoRefused) return error(409, "github", e.message);
      if (e instanceof GitHubError) return error(502, "github_unavailable", e.message);
      console.error(`cloud account: ${e instanceof Error ? e.name : "error"}`);
      return error(500, "internal");
    }
  };
}
