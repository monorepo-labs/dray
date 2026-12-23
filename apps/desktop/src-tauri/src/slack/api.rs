//! What this machine says back to Slack, by way of the site (`apps/web`'s
//! `lib/slack`), which holds Slack's token and draws the buttons.

use std::time::Duration;

use serde_json::{json, Value};

/// A 429 is waited out this many times before the call is given up on.
const RETRIES: usize = 4;
const TIMEOUT: Duration = Duration::from_secs(20);

/// Why a call failed: what the site or Slack said, or that neither answered.
#[derive(Debug, Clone, PartialEq)]
pub enum ApiError {
    Refused(u16, String),
    Unreachable(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Refused(status, code) => write!(f, "the site answered {status} {code}"),
            ApiError::Unreachable(why) => write!(f, "could not reach the site: {why}"),
        }
    }
}

/// Whose credential a call carries.
#[derive(Clone)]
pub enum Token {
    /// This machine's link, read afresh, since linking again replaces it.
    Linked,
    #[cfg(test)]
    Fixed(String),
}

#[derive(Clone)]
pub struct Api {
    pub site: String,
    pub token: Token,
}

impl Api {
    async fn token(&self) -> Option<String> {
        match &self.token {
            Token::Linked => crate::org_link::held_token(&self.site).await,
            #[cfg(test)]
            Token::Fixed(token) => Some(token.clone()),
        }
    }

    pub async fn call(&self, method: reqwest::Method, path: &str, body: &Value) -> Result<Value, ApiError> {
        let Some(token) = self.token().await else {
            return Err(ApiError::Refused(401, "not_linked".into()));
        };
        let unreachable = |e: reqwest::Error| ApiError::Unreachable(e.without_url().to_string());
        for attempt in 0.. {
            let request = crate::http().request(method.clone(), format!("{}{path}", self.site)).bearer_auth(&token).timeout(TIMEOUT);
            let answer = request
                .header("content-type", "application/json")
                .body(body.to_string())
                .send()
                .await
                .map_err(unreachable)?;
            let status = answer.status();
            let said: Value = answer.json().await.unwrap_or_default();
            if status.as_u16() == 429 && attempt < RETRIES {
                tokio::time::sleep(Duration::from_secs(said["wait"].as_u64().unwrap_or(1).clamp(1, 60))).await;
                continue;
            }
            let code = || said["error"].as_str().unwrap_or_default().to_string();
            return match status.as_u16() {
                200..=299 => Ok(said),
                429 | 500.. => Err(ApiError::Unreachable(format!("{status} {}", code()))),
                status => Err(ApiError::Refused(status, code())),
            };
        }
        unreachable!("the loop returns or continues")
    }

    async fn post(&self, place: &str, thread: &str, mut body: Value) -> Result<Value, ApiError> {
        body["place"] = json!(place);
        body["thread"] = json!(thread);
        self.call(reqwest::Method::POST, "/api/slack/machine/post", &body).await
    }

    /// Posts, answering the site's name for the message.
    pub async fn say(&self, place: &str, thread: &str, body: Value) -> Result<String, ApiError> {
        Ok(self.post(place, thread, body).await?["id"].as_str().unwrap_or_default().to_string())
    }

    /// Rewrites one of this machine's own messages, without its buttons.
    pub async fn edit(&self, place: &str, thread: &str, post: &str, text: &str) -> Result<(), ApiError> {
        self.post(place, thread, json!({ "edit": post, "text": text })).await.map(drop)
    }

    /// A line only `user` sees.
    pub async fn whisper(&self, place: &str, thread: &str, user: &str, text: &str) -> Result<(), ApiError> {
        self.post(place, thread, json!({ "only": user, "text": text })).await.map(drop)
    }
}
