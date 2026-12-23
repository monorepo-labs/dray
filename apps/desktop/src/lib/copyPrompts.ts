/// Every prompt a Copy button in the app hands the reader's own AI. Each
/// says what to do and names the docs page to follow, never the steps
/// themselves, so a change to the steps ships with the docs rather than
/// waiting on an app release.
const DOCS = "https://www.drayhq.com/docs";

export const SANDBOX_PLUGIN_PROMPT = `Make a Dray sandbox plugin for <my sandbox provider> and add it to Dray. Follow the guide at ${DOCS}/plugins/sandboxes.`;

export const LIST_PLUGIN_PROMPT = `Make a Dray plugin for <my sandbox provider> and list it in the Dray marketplace. Follow the guide at ${DOCS}/plugins/list-your-plugin.`;

export const LIST_TRACKER_PROMPT = `Make a Dray plugin for <my issue tracker> and list it in the Dray marketplace. Follow the guide at ${DOCS}/plugins/list-your-plugin.`;

export const TAILSCALE_PROMPT = `Set up Tailscale on this machine so the Dray server on it can be reached over my tailnet. Follow the guide at ${DOCS}/reference/remote-access#set-it-up-with-an-agent.`;

export const CONNECT_ASSISTANT_PROMPT = `Connect yourself to my Dray servers over MCP. Follow the guide at ${DOCS}/reference/assistants#ask-an-agent-to-connect-itself.`;

export const COPY_PROMPTS = [SANDBOX_PLUGIN_PROMPT, LIST_PLUGIN_PROMPT, LIST_TRACKER_PROMPT, TAILSCALE_PROMPT, CONNECT_ASSISTANT_PROMPT];

/// Why a server isn't there to pick for an assistant, and how to add one.
export const SERVERS_FOR_ASSISTANTS_URL = `${DOCS}/reference/missing-server`;
