//! Client CDP minimal (Chrome DevTools Protocol) sur WebSocket.
//!
//! - une tâche d'écriture, une tâche de lecture ;
//! - les réponses sont routées par `id` vers des `oneshot` ;
//! - les événements partent sur un canal `broadcast` ;
//! - certains événements sont traités directement dans la boucle de lecture,
//!   sans aller-retour applicatif : requêtes bloquées (`Fetch.requestPaused`)
//!   et boîtes de dialogue JS (`Page.javascriptDialogOpening`).

use anyhow::{anyhow, bail, Result};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

#[derive(Debug)]
pub struct Event {
    pub method: String,
    pub params: Value,
    pub session: Option<String>,
}

type Reply = std::result::Result<Value, String>;
type Pending = Mutex<HashMap<u64, oneshot::Sender<Reply>>>;

pub struct Cdp {
    out: mpsc::UnboundedSender<String>,
    next: Arc<AtomicU64>,
    pending: Arc<Pending>,
    events: broadcast::Sender<Arc<Event>>,
    /// Nombre de requêtes réseau bloquées (images, médias, polices, pubs…).
    pub blocked: Arc<AtomicU64>,
    pub closed: Arc<AtomicBool>,
}

fn fire(out: &mpsc::UnboundedSender<String>, next: &AtomicU64, method: &str, params: Value, session: Option<&str>) {
    let id = next.fetch_add(1, Ordering::Relaxed);
    let mut msg = json!({ "id": id, "method": method, "params": params });
    if let Some(s) = session {
        msg["sessionId"] = json!(s);
    }
    let _ = out.send(msg.to_string());
}

impl Cdp {
    pub async fn connect(url: &str) -> Result<Arc<Self>> {
        let (ws, _) = tokio_tungstenite::connect_async(url).await?;
        let (mut sink, mut stream) = ws.split();
        let (out, mut out_rx) = mpsc::unbounded_channel::<String>();

        tokio::spawn(async move {
            while let Some(s) = out_rx.recv().await {
                if sink.send(Message::Text(s)).await.is_err() {
                    break;
                }
            }
        });

        let next = Arc::new(AtomicU64::new(1));
        let pending: Arc<Pending> = Arc::new(Mutex::new(HashMap::new()));
        let (events, _) = broadcast::channel(8192);
        let blocked = Arc::new(AtomicU64::new(0));
        let closed = Arc::new(AtomicBool::new(false));

        {
            let (pending, events, out, next, blocked, closed) =
                (pending.clone(), events.clone(), out.clone(), next.clone(), blocked.clone(), closed.clone());
            tokio::spawn(async move {
                while let Some(msg) = stream.next().await {
                    let text = match msg {
                        Ok(Message::Text(t)) => t,
                        Ok(Message::Binary(b)) => match String::from_utf8(b) {
                            Ok(s) => s,
                            Err(_) => continue,
                        },
                        Ok(Message::Close(_)) | Err(_) => break,
                        _ => continue,
                    };
                    let Ok(mut v) = serde_json::from_str::<Value>(&text) else { continue };

                    if let Some(id) = v.get("id").and_then(Value::as_u64) {
                        if let Some(tx) = pending.lock().unwrap().remove(&id) {
                            let r = match v.get("error") {
                                Some(e) => Err(e.get("message").and_then(Value::as_str).unwrap_or("erreur CDP").to_string()),
                                None => Ok(v.get_mut("result").map(Value::take).unwrap_or(Value::Null)),
                            };
                            let _ = tx.send(r);
                        }
                        continue;
                    }

                    let method = v.get("method").and_then(Value::as_str).unwrap_or_default().to_string();
                    let session = v.get("sessionId").and_then(Value::as_str).map(String::from);
                    let params = v.get_mut("params").map(Value::take).unwrap_or(Value::Null);

                    // Traitements immédiats, sans passer par l'application.
                    match method.as_str() {
                        "Fetch.requestPaused" => {
                            blocked.fetch_add(1, Ordering::Relaxed);
                            fire(&out, &next, "Fetch.failRequest",
                                json!({ "requestId": params["requestId"], "errorReason": "BlockedByClient" }),
                                session.as_deref());
                            continue;
                        }
                        "Page.javascriptDialogOpening" => {
                            fire(&out, &next, "Page.handleJavaScriptDialog", json!({ "accept": true }), session.as_deref());
                        }
                        _ => {}
                    }
                    let _ = events.send(Arc::new(Event { method, params, session }));
                }
                closed.store(true, Ordering::Relaxed);
                for (_, tx) in pending.lock().unwrap().drain() {
                    let _ = tx.send(Err("connexion CDP fermée".into()));
                }
            });
        }

        Ok(Arc::new(Self { out, next, pending, events, blocked, closed }))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Event>> {
        self.events.subscribe()
    }

    pub async fn call(&self, method: &str, params: Value, session: Option<&str>) -> Result<Value> {
        if self.closed.load(Ordering::Relaxed) {
            bail!("connexion CDP fermée");
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        let mut msg = json!({ "id": id, "method": method, "params": params });
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        self.out.send(msg.to_string()).map_err(|_| anyhow!("connexion CDP fermée"))?;
        match tokio::time::timeout(Duration::from_secs(60), rx).await {
            Ok(Ok(Ok(v))) => Ok(v),
            Ok(Ok(Err(e))) => bail!("{method} : {e}"),
            Ok(Err(_)) => bail!("connexion CDP fermée"),
            Err(_) => {
                self.pending.lock().unwrap().remove(&id);
                bail!("{method} : délai dépassé")
            }
        }
    }
}
