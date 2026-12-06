export const runtime = "nodejs";

/// Where an app from before #1858 posts a Claude subscription token and signs
/// out. Cloud keeps none now, so both are refused with what to do instead.
/// The sign-out deletes nothing: the tokens kept before stay until someone
/// decides otherwise.
const gone = () =>
  Response.json({ error: "gone", message: "Cloud runs Claude on your Anthropic API key now. Update Dray to add one." }, { status: 410 });

export const PUT = gone;
export const DELETE = gone;
