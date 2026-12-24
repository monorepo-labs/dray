use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use dray_core::machines::{Socket, admit_with};
use dray_core::serve::{PORT_FILE, PROTOCOL};
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;

use crate::{Reply, Signal};

/// Local, so retried at once: a restarted server is back within a second.
const RETRY: Duration = Duration::from_millis(500);
const PING_EVERY: Duration = Duration::from_secs(15);
/// Three missed pings.
const SILENCE: Duration = Duration::from_secs(45);
/// How long a call waits for a connection before it fails, so a server
/// restarting never reads as sessions gone.
const PATIENCE: Duration = Duration::from_secs(20);

/// What the React app calls the server on this machine, on every OS.
const SERVER: &str = "This Mac";

type Done = Box<dyn FnOnce(Reply) + Send>;
type OnSignal = Arc<dyn Fn(Signal) + Send + Sync>;

struct Call {
    cmd: String,
    args: Value,
    done: Done,
    asked: Instant,
}

/// The running connection. Dropping every clone ends its thread.
#[derive(Clone)]
pub struct Live {
    calls: UnboundedSender<Call>,
}

impl Live {
    pub(crate) fn start(on_signal: OnSignal) -> Live {
        let (calls, inbox) = unbounded_channel();
        std::thread::Builder::new()
            .name("wire".into())
            .spawn(move || {
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .expect("could not start the wire's runtime")
                    .block_on(run(inbox, on_signal, dial))
            })
            .expect("could not start the wire's thread");
        Live { calls }
    }

    pub(crate) fn call(&self, cmd: &str, args: Value, done: impl FnOnce(Reply) + Send + 'static) {
        let call = Call {
            cmd: cmd.into(),
            args,
            done: Box::new(done),
            asked: Instant::now(),
        };
        if let Err(unsent) = self.calls.send(call) {
            (unsent.0.done)(Err("Dray is closing".into()));
        }
    }
}

async fn run(mut inbox: UnboundedReceiver<Call>, on_signal: OnSignal, dial: impl AsyncFn() -> Result<Socket, String>) {
    let mut waiting: Vec<Call> = Vec::new();
    let mut last_reason = String::new();
    loop {
        let reason = match dial().await {
            Ok(socket) => {
                last_reason.clear();
                on_signal(Signal::Up);
                match serve(socket, &mut inbox, std::mem::take(&mut waiting), &on_signal).await {
                    Some(reason) => reason,
                    None => return,
                }
            }
            Err(reason) => reason,
        };
        if reason != last_reason {
            log::info!("not connected: {reason}");
            on_signal(Signal::Down(reason.clone()));
            last_reason = reason;
        }

        let retry = tokio::time::sleep(RETRY);
        tokio::pin!(retry);
        loop {
            tokio::select! {
                _ = &mut retry => break,
                call = inbox.recv() => match call {
                    Some(call) => waiting.push(call),
                    None => return,
                },
            }
        }
        for late in waiting.extract_if(.., |c| c.asked.elapsed() > PATIENCE) {
            (late.done)(Err(last_reason.clone().into()));
        }
    }
}

/// Reads the port and token afresh each time: the server picks a new port every start.
async fn dial() -> Result<Socket, String> {
    let home = dray_core::store::get_home_app_dir()
        .await
        .map_err(|e| format!("{e:#}"))?;
    let read = async |name: &str| tokio::fs::read_to_string(home.join(name)).await;
    let (Ok(port), Ok(token)) = (read(PORT_FILE).await, read("serve-token").await) else {
        return Err(format!("no Dray server is running on {}", home.display()));
    };
    let port = port.lines().next().unwrap_or_default().trim().to_string();
    // Never `host`: this app has no browser to lend the server yet.
    let hello = json!({ "v": PROTOCOL, "token": token.trim(), "client": "desktop" });
    admit_with(&format!("ws://127.0.0.1:{port}"), hello)
        .await
        .map(|(socket, _)| socket)
}

/// Carries one connection until it drops, and answers why. `None` once the app is gone.
async fn serve(
    socket: Socket,
    inbox: &mut UnboundedReceiver<Call>,
    waiting: Vec<Call>,
    on_signal: &OnSignal,
) -> Option<String> {
    let (mut out, mut frames) = socket.split();
    let mut pending: HashMap<u64, Done> = HashMap::new();
    let mut next_id = 0u64;
    let mut ping = tokio::time::interval(PING_EVERY);
    let mut heard = Instant::now();
    let mut waiting = waiting.into_iter();
    let mut gone = false;

    let why = loop {
        let mut send = None;
        if let Some(call) = waiting.next() {
            send = Some(call);
        } else {
            tokio::select! {
                call = inbox.recv() => match call {
                    Some(call) => send = Some(call),
                    None => { gone = true; break String::new() }
                },
                frame = frames.next() => {
                    heard = Instant::now();
                    match frame {
                        Some(Ok(Message::Text(text))) => take(&text, &mut pending, on_signal),
                        Some(Ok(Message::Close(_))) | None => break "the server closed the connection".into(),
                        Some(Ok(_)) => {}
                        Some(Err(e)) => break e.to_string(),
                    }
                }
                _ = ping.tick() => {
                    if heard.elapsed() > SILENCE {
                        break "the server stopped answering".into();
                    }
                    if let Err(e) = out.send(Message::Ping(Vec::new().into())).await {
                        break e.to_string();
                    }
                }
            }
        }
        if let Some(call) = send {
            next_id += 1;
            let frame = json!({ "id": next_id, "cmd": call.cmd, "args": call.args }).to_string();
            pending.insert(next_id, call.done);
            if let Err(e) = out.send(Message::text(frame)).await {
                break e.to_string();
            }
        }
    };
    // A write that was sent may have landed. Its caller tells it from one that
    // never went by these words, which are servers.rs's.
    for done in pending.into_values() {
        done(Err(format!("lost the connection to {SERVER}").into()));
    }
    for call in waiting {
        (call.done)(Err(why.clone().into()));
    }
    (!gone).then_some(why)
}

fn take(text: &str, pending: &mut HashMap<u64, Done>, on_signal: &OnSignal) {
    let mut frame: Value = match serde_json::from_str(text) {
        Ok(frame) => frame,
        Err(e) => return log::warn!("unreadable frame: {e}"),
    };
    if let Some(name) = frame["event"].as_str().map(str::to_string) {
        return on_signal(Signal::Event {
            name,
            payload: frame["payload"].take(),
        });
    }
    let Some(done) = frame["id"].as_u64().and_then(|id| pending.remove(&id)) else {
        return log::debug!("frame for no one: {text:.200}");
    };
    done(match frame.get_mut("err") {
        Some(err) => Err(err.take()),
        None => Ok(frame["ok"].take()),
    });
}

#[cfg(test)]
mod tests {
    use tokio::net::{TcpListener, TcpStream};
    use tokio_tungstenite::{WebSocketStream, accept_async};

    use super::*;

    /// A server's end of the next connection, its hello answered.
    async fn admit(listener: &TcpListener) -> WebSocketStream<TcpStream> {
        let mut socket = accept_async(listener.accept().await.unwrap().0).await.unwrap();
        socket.next().await.unwrap().unwrap();
        socket.send(Message::text("{}")).await.unwrap();
        socket
    }

    async fn asked(socket: &mut WebSocketStream<TcpStream>) -> Value {
        loop {
            if let Message::Text(text) = socket.next().await.unwrap().unwrap() {
                return serde_json::from_str(&text).unwrap();
            }
        }
    }

    async fn listen() -> (TcpListener, String) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        (listener, url)
    }

    async fn connect(url: &str) -> Result<Socket, String> {
        admit_with(url, json!({})).await.map(|(socket, _)| socket)
    }

    fn call(cmd: &str) -> (Call, UnboundedReceiver<Reply>) {
        let (tell, told) = unbounded_channel();
        let call = Call {
            cmd: cmd.into(),
            args: Value::Null,
            done: Box::new(move |reply| drop(tell.send(reply))),
            asked: Instant::now(),
        };
        (call, told)
    }

    #[tokio::test]
    async fn a_drop_fails_the_call_that_was_sent_and_sends_the_one_that_was_not() {
        let (listener, url) = listen().await;
        let (calls, inbox) = unbounded_channel();
        let client = tokio::spawn(run(inbox, Arc::new(|_| {}), async move || connect(&url).await));

        let (sent, mut sent_told) = call("comment_issue");
        assert!(calls.send(sent).is_ok());
        let mut first = admit(&listener).await;
        assert_eq!(asked(&mut first).await["cmd"], "comment_issue");
        drop(first);
        let lost = Some(Err("lost the connection to This Mac".into()));
        assert_eq!(sent_told.recv().await, lost);

        let (unsent, mut unsent_told) = call("get_issue");
        assert!(calls.send(unsent).is_ok());
        let mut second = admit(&listener).await;
        // The comment is not sent again.
        let next = asked(&mut second).await;
        assert_eq!(next["cmd"], "get_issue");
        let answer = json!({ "id": next["id"], "ok": 7 }).to_string();
        second.send(Message::text(answer)).await.unwrap();
        assert_eq!(unsent_told.recv().await, Some(Ok(json!(7))));

        drop(calls);
        client.await.unwrap();
    }

    #[tokio::test]
    async fn a_call_that_never_went_is_not_said_to_be_lost() {
        let (listener, url) = listen().await;
        let (socket, _server) = tokio::join!(connect(&url), admit(&listener));
        let mut socket = socket.unwrap();
        socket.close(None).await.unwrap();

        // The first may have gone out as the socket died. The second did not.
        let (sent, mut sent_told) = call("comment_issue");
        let (unsent, mut unsent_told) = call("create_issue");
        let (_calls, mut inbox) = unbounded_channel();
        let on_signal: OnSignal = Arc::new(|_| {});
        let why = serve(socket, &mut inbox, vec![sent, unsent], &on_signal).await.unwrap();
        let lost = Some(Err("lost the connection to This Mac".into()));
        assert_eq!(sent_told.recv().await, lost);
        assert_eq!(unsent_told.recv().await, Some(Err(why.into())));
    }
}
