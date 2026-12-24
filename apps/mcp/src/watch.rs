//! Calls whose access may be taken away while they run.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc,
    },
    time::Duration,
};

use dray_mcp::{catalog, Access};
use serde_json::Value;

use crate::{
    protocol::{self, Tools},
    router::Everywhere,
    site::{No, Session, Site, SITE_AWAY},
};

/// How often a running wait looks at its access. The site's last answer is
/// shared with new calls, so a wait ends when a new call would be refused.
const BEAT: Duration = Duration::from_secs(1);

/// One caller's tools, under the access it has at each call. A wait ends with
/// its access.
pub struct Watched<'a> {
    tools: Everywhere<'a>,
    site: &'a Site,
    token: &'a str,
    signed_out: AtomicBool,
}

impl<'a> Watched<'a> {
    pub fn new(tools: Everywhere<'a>, site: &'a Site, token: &'a str) -> Self {
        Watched { tools, site, token, signed_out: AtomicBool::new(false) }
    }

    /// Whether a call found the assistant signed out since it arrived.
    pub fn signed_out(&self) -> bool {
        self.signed_out.load(Relaxed)
    }

    fn refused(&self) -> Value {
        self.signed_out.store(true, Relaxed);
        protocol::result(Err("Not signed in.".into()))
    }

    /// Comes back once `tools` may no longer do this, with what the
    /// connection has now, or `None` when it was signed out.
    async fn changed(&self, tools: &Everywhere<'_>, name: &str) -> Option<Arc<Session>> {
        loop {
            tokio::time::sleep(BEAT).await;
            match self.site.session(self.token).await {
                Ok(now) => {
                    let allowed = now.access == Access::Full || catalog::reads(name) == Some(true);
                    let reached = tools.waiting_on().is_none_or(|on| now.servers.iter().any(|s| s.id == on));
                    if !(allowed && reached) {
                        return Some(now);
                    }
                }
                Err(No::Token) => return None,
                // Nobody said the access is gone.
                Err(No::Site) => {}
            }
        }
    }
}

/// Whether a call only waits, so it can be cut off and made again freely.
fn waits(params: &Value) -> bool {
    let name = params["name"].as_str().unwrap_or_default();
    name.starts_with("wait_for_") || (matches!(name, "use_browser" | "use_terminal") && params["arguments"]["action"] == "wait")
}

impl Tools for Watched<'_> {
    fn instructions(&self) -> String {
        self.tools.instructions()
    }

    fn version(&self) -> &str {
        self.tools.version()
    }

    fn list(&self) -> Vec<Value> {
        self.tools.list()
    }

    async fn call(&self, params: &Value) -> Option<Value> {
        // Asked for each call: one before it in a batch may have run for a
        // while. The site's last answer is held, so this is no new question.
        let mut session = match self.site.session(self.token).await {
            Ok(session) => session,
            Err(No::Token) => return Some(self.refused()),
            Err(No::Site) => return Some(protocol::result(Err(SITE_AWAY.into()))),
        };
        let name = params["name"].as_str().unwrap_or_default();
        loop {
            // Made again under what is left, it is refused as a new call is.
            let tools = self.tools.under(session);
            if !waits(params) {
                return tools.call(params).await;
            }
            session = tokio::select! {
                answer = tools.call(params) => return answer,
                now = self.changed(&tools, name) => match now {
                    Some(now) => now,
                    None => return Some(self.refused()),
                },
            };
        }
    }
}
