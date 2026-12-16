//! API HTTP JSON locale : `POST /{outil}` avec les arguments en JSON.

use crate::service::{tools, Service};
use anyhow::Result;
use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

pub async fn serve(svc: Arc<Service>, port: u16) -> Result<()> {
    let app = Router::new()
        .route("/", get(|| async { "domlite ok\n" }))
        .route("/tools", get(|| async { Json(tools()) }))
        .route("/:tool", post(call))
        .with_state(svc);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    eprintln!("domlite : API sur http://127.0.0.1:{port}  (POST /goto, /act, /observe, /index, /text)");
    axum::serve(listener, app).await?;
    Ok(())
}

async fn call(
    State(svc): State<Arc<Service>>,
    Path(tool): Path<String>,
    Query(q): Query<HashMap<String, String>>,
    body: Bytes,
) -> Response {
    let args: Value = if body.is_empty() {
        json!({})
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error": format!("JSON invalide : {e}") }))).into_response(),
        }
    };
    let text = q.get("format").map(|f| f == "text").unwrap_or(false);
    match svc.call(&tool, args).await {
        Ok(v) if text => (StatusCode::OK, v).into_response(),
        Ok(v) => Json(json!({ "ok": true, "view": v })).into_response(),
        Err(e) if text => (StatusCode::BAD_REQUEST, format!("Erreur : {e:#}")).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "error": format!("{e:#}") }))).into_response(),
    }
}
