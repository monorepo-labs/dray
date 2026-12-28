//! Asks a vendor about a pasted key before it is saved on a sandbox, each by
//! its own free read that wants a key. A made-up key used to read "Signed in".

use std::time::Duration;

/// How a vendor takes its key.
enum Sent {
    Bearer,
    /// A header of its own, the key bare.
    Header(&'static str),
}

struct Vendor {
    label: &'static str,
    url: &'static str,
    sent: Sent,
}

/// The vendors with a free read that refuses a bad key, by pi's and omp's
/// provider ids. Each was seen refusing one (2026-12-28). A provider not here
/// is saved unasked: NVIDIA's list answers anyone, Azure's address is the
/// reader's own, and the rest document no such read.
fn vendor(id: &str) -> Option<Vendor> {
    let (label, url) = match id {
        "anthropic" => ("Anthropic", "https://api.anthropic.com/v1/models?limit=1"),
        "cerebras" => ("Cerebras", "https://api.cerebras.ai/v1/models"),
        "deepseek" => ("DeepSeek", "https://api.deepseek.com/models"),
        "fireworks" => ("Fireworks", "https://api.fireworks.ai/inference/v1/models"),
        "google" => ("Google", "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1"),
        "groq" => ("Groq", "https://api.groq.com/openai/v1/models"),
        "huggingface" => ("Hugging Face", "https://huggingface.co/api/whoami-v2"),
        "mistral" => ("Mistral", "https://api.mistral.ai/v1/models"),
        "moonshotai" => ("Moonshot AI", "https://api.moonshot.ai/v1/models"),
        "moonshotai-cn" => ("Moonshot AI CN", "https://api.moonshot.cn/v1/models"),
        "openai" => ("OpenAI", "https://api.openai.com/v1/models"),
        // Its model list is public.
        "openrouter" => ("OpenRouter", "https://openrouter.ai/api/v1/key"),
        "together" => ("Together AI", "https://api.together.xyz/v1/models"),
        "vercel-ai-gateway" => ("Vercel AI Gateway", "https://ai-gateway.vercel.sh/v1/credits"),
        "xai" => ("xAI", "https://api.x.ai/v1/models"),
        "zai" => ("Z.AI", "https://api.z.ai/api/paas/v4/models"),
        _ => return None,
    };
    let sent = match id {
        "anthropic" => Sent::Header("x-api-key"),
        "google" => Sent::Header("x-goog-api-key"),
        _ => Sent::Bearer,
    };
    Some(Vendor { label, url, sent })
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Takes,
    Refuses,
    CannotSay,
}

/// Only a plain "bad key" refuses. A key short of a permission, out of credit
/// or rate limited is a real one, and so may be one whose read has moved.
fn verdict(status: u16, body: &str) -> Verdict {
    match status {
        401 => Verdict::Refuses,
        // Google's and xAI's word for it.
        400 if body.contains("API_KEY_INVALID") || body.contains("Incorrect API key") => Verdict::Refuses,
        500.. => Verdict::CannotSay,
        _ => Verdict::Takes,
    }
}

/// Whether `key` works, for `agent` ([`super::AGENTS`]' id and label) and the
/// provider picked where it has several. The error is the dialog's line.
pub async fn check(agent: (&str, &str), provider: Option<&str>, key: &str) -> Result<(), String> {
    let (id, who) = match agent.0 {
        "claude" => ("anthropic", Some(agent.1)),
        "codex" => ("openai", Some(agent.1)),
        _ => (provider.unwrap_or_default(), None),
    };
    match vendor(id) {
        Some(v) => ask(&v, who.unwrap_or(v.label), key).await,
        None => Ok(()),
    }
}

async fn ask(v: &Vendor, who: &str, key: &str) -> Result<(), String> {
    let request = crate::http().get(v.url).timeout(Duration::from_secs(20));
    let request = match v.sent {
        Sent::Bearer => request.bearer_auth(key),
        Sent::Header(name) => request.header(name, key),
    };
    // Anthropic answers nothing without it, and nobody else reads it.
    let request = request.header("anthropic-version", "2023-06-01");
    let unreached = || format!("{} couldn't be reached, so the key wasn't saved. Try again.", v.label);
    let answer = request.send().await.map_err(|_| unreached())?;
    let status = answer.status().as_u16();
    let body = if status == 400 { answer.text().await.map_err(|_| unreached())? } else { String::new() };
    match verdict(status, &body) {
        Verdict::Takes => Ok(()),
        Verdict::Refuses => Err(format!("{who} didn't accept that key.")),
        Verdict::CannotSay => Err(format!("{} couldn't check the key, so it wasn't saved. Try again.", v.label)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A vendor answering one call with `status` and `body`; what it was sent.
    async fn answering(status: &str, body: &str, sent: Sent) -> (Result<(), String>, String) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1/models", listener.local_addr().unwrap()).leak();
        let reply = format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
        let heard = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut heard = Vec::new();
            while !heard.ends_with(b"\r\n\r\n") {
                let mut part = [0; 1024];
                let n = socket.read(&mut part).await.unwrap();
                heard.extend_from_slice(&part[..n]);
            }
            socket.write_all(reply.as_bytes()).await.unwrap();
            String::from_utf8(heard).unwrap().to_lowercase()
        });
        let answer = ask(&Vendor { label: "Anthropic", url, sent }, "Claude", "k-1").await;
        (answer, heard.await.unwrap())
    }

    #[tokio::test]
    async fn a_key_the_vendor_refuses_is_said_in_the_agents_name() {
        let (answer, heard) = answering("401 Unauthorized", "{}", Sent::Header("x-api-key")).await;
        assert_eq!(answer, Err("Claude didn't accept that key.".into()));
        assert!(heard.contains("x-api-key: k-1\r\n") && heard.contains("anthropic-version: 2023-06-01\r\n"));
    }

    #[tokio::test]
    async fn a_key_the_vendor_takes_passes() {
        let (answer, heard) = answering("200 OK", "{}", Sent::Bearer).await;
        assert_eq!(answer, Ok(()));
        assert!(heard.contains("authorization: bearer k-1\r\n"));
    }

    #[tokio::test]
    async fn a_vendor_down_or_out_of_reach_is_never_a_refusal() {
        let (answer, _) = answering("503 Service Unavailable", "", Sent::Bearer).await;
        assert_eq!(answer, Err("Anthropic couldn't check the key, so it wasn't saved. Try again.".into()));

        // Bound and let go, so nothing listens there.
        let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let v = Vendor { label: "Anthropic", url: format!("http://{gone}/").leak(), sent: Sent::Bearer };
        assert_eq!(ask(&v, "Claude", "k-1").await, Err("Anthropic couldn't be reached, so the key wasn't saved. Try again.".into()));
    }

    /// The bodies are Google's and xAI's own, cut short (2026-12-28).
    #[test]
    fn only_a_plain_bad_key_refuses() {
        assert_eq!(verdict(400, r#"{"error":{"details":[{"reason":"API_KEY_INVALID"}]}}"#), Verdict::Refuses);
        assert_eq!(verdict(400, r#"{"code":"invalid-argument","error":"Incorrect API key provided."}"#), Verdict::Refuses);
        for real in [200, 400, 402, 403, 404, 429] {
            assert_eq!(verdict(real, "{}"), Verdict::Takes, "{real}");
        }
    }

    #[tokio::test]
    async fn a_provider_with_no_such_read_is_saved_unasked() {
        assert_eq!(check(("pi", "pi"), Some("nvidia"), "anything").await, Ok(()));
    }

    /// Every id in the table is one a sign-in offers, or it checks nothing.
    #[test]
    fn omps_providers_are_all_checked() {
        let offered = crate::accounts::sign_in_choices(crate::harness::Harness::Omp).providers;
        assert!(!offered.is_empty());
        for p in offered {
            assert!(vendor(&p.id).is_some(), "{}", p.id);
        }
    }
}
