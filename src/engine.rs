//! Moteur : une page Chromium pilotée en CDP, avec l'agent JS injecté.

use crate::browser::{self, Browser, Options};
use crate::cdp::{Cdp, Event};
use crate::render::{Cache, Diff};
use anyhow::{anyhow, bail, Result};
use futures_util::future::try_join_all;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::broadcast::{error::RecvError, Receiver};

const AGENT_SRC: &str = include_str!("agent.js");

/// Source de l'agent en ASCII pur (accents → `\uXXXX`, tous dans des chaînes, gabarits ou regex) :
/// Chromium traite bien plus vite une source ASCII (évaluation de l'agent : 3,4 → 1,4 ms).
fn agent_js() -> &'static str {
    static S: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    S.get_or_init(|| {
        let mut o = String::with_capacity(AGENT_SRC.len() + 1024);
        // Bandeaux de consentement laissés tels quels (refus automatique désactivé).
        if std::env::var_os("DOMLITE_KEEP_CONSENT").is_some() {
            o.push_str("window.__dlKeepConsent=1;");
        }
        for c in AGENT_SRC.chars() {
            if c.is_ascii() {
                o.push(c);
            } else {
                for u in c.encode_utf16(&mut [0; 2]) {
                    o.push_str(&format!("\\u{u:04x}"));
                }
            }
        }
        o
    })
}

/// Décode une sortie de l'agent (`out` dans agent.js) : JSON, ou `b64:` + base64 de l'UTF-8 du JSON.
fn unpack(s: &str) -> Result<String> {
    let Some(b) = s.strip_prefix("b64:") else { return Ok(s.to_string()) };
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let b = b.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(b.len() * 3 / 4);
    for ch in b.chunks(4) {
        let mut n = 0u32;
        for (k, &c) in ch.iter().enumerate() {
            n |= val(c).ok_or_else(|| anyhow!("base64 invalide"))? << (18 - 6 * k);
        }
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..ch.len() - 1]);
    }
    Ok(String::from_utf8(out)?)
}
/// Onglets de lecture : page masquée avant tout rendu (feuille adoptée, posée avant même `<html>`).
const HIDE_JS: &str = "(()=>{try{const s=new CSSStyleSheet();s.replaceSync('html{display:none!important}');\
document.adoptedStyleSheets=[...document.adoptedStyleSheets,s];Object.defineProperty(window,'__dlhide',{value:s});}catch(_){}})()";

/// `DOMLITE_TRACE=1` : affiche la durée de chaque phase sur stderr.
fn trace_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("DOMLITE_TRACE").is_some())
}
fn lap(t: &mut Instant, what: &str) {
    if trace_on() {
        eprintln!("  ⏱ {what:<10} {:>7.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
    *t = Instant::now();
}
const NAV_TIMEOUT: Duration = Duration::from_secs(15);
/// Attente maximale d'un contenu quand la page est encore vide après `goto`.
const BLANK_WAIT: Duration = Duration::from_secs(5);
/// Taille max (caractères) d'un index complet ; au-delà on privilégie l'écran visible.
pub const BUDGET: usize = 2500;

/// Ressources inutiles pour naviguer : jamais téléchargées.
const BLOCKED_TYPES: &[&str] = &["Image", "Media", "Font"];
/// Régies publicitaires et traqueurs courants (tous types de requêtes).
const AD_DOMAINS: &[&str] = &[
    "doubleclick.net", "googlesyndication.com", "googleadservices.com", "google-analytics.com",
    "googletagservices.com", "adservice.google.com", "amazon-adsystem.com", "adnxs.com", "criteo.com",
    "criteo.net", "taboola.com", "outbrain.com", "scorecardresearch.com", "hotjar.com", "adsrvr.org",
    "rubiconproject.com", "pubmatic.com", "openx.net", "casalemedia.com", "moatads.com", "quantserve.com",
    "smartadserver.com", "teads.tv", "adform.net", "yieldmo.com", "media.net", "bidswitch.net",
    "3lift.com", "sharethrough.com", "connect.facebook.net", "facebook.com/tr", "ads-twitter.com",
    "analytics.tiktok.com", "bat.bing.com", "clarity.ms", "doubleverify.com", "adsafeprotected.com",
    // Mesure d'audience, identifiants publicitaires, enchères : aucun effet sur le contenu, mais du réseau
    // et du JS qui retardent la stabilité de la page. (Pas les gestionnaires de consentement : certains
    // sites attendent leur réponse pour afficher le contenu ; pas l'A/B testing : il change le contenu.)
    "googletagmanager.com", "indexww.com", "rlcdn.com", "id5-sync.com", "id5-tech.io", "crwdcntrl.net",
    "mediarithmics.com", "pbstck.com", "first-id.fr", "getjad.io", "getjan.io", "mrf.io", "sparteo.com",
    "flashb.id", "utiqcontent.com", "wysistat.com", "adnami.io", "opecloud.com", "fastclick.net",
    "amplitude.com", "cloudflareinsights.com", "mixpanel.com", "segment.io", "segment.com/analytics",
    "heapanalytics.com", "nr-data.net", "js-agent.newrelic.com", "fullstory.com", "mouseflow.com",
    "chartbeat.com", "chartbeat.net", "parsely.com", "omtrdc.net", "2o7.net", "demdex.net", "mc.yandex.ru",
    "hm.baidu.com", "snap.licdn.com", "px.ads.linkedin.com", "ct.pinterest.com", "sc-static.net",
    "adsymptotic.com", "browser-intake-datadoghq.com", "lr-ingest.io", "sirdata.com",
];

/// Actions exécutées dans la page, groupées en un seul `Runtime.evaluate`.
const PAGE_OPS: &[&str] = &["click", "hover", "focus", "fill", "clear", "select", "check", "submit", "scroll", "wait_for", "text"];

#[derive(Default)]
struct NavWatch {
    started: bool,
    done: bool,
    /// Adresse du nouveau document (cadre principal), d'après CDP.
    url: Option<String>,
}

impl NavWatch {
    fn feed(&mut self, ev: &Event, sid: &str, frame: &str) {
        if ev.session.as_deref() != Some(sid) {
            return;
        }
        let main = ev.params.get("frameId").and_then(Value::as_str) == Some(frame);
        match ev.method.as_str() {
            "Page.frameStartedLoading" | "Page.frameRequestedNavigation" | "Page.frameScheduledNavigation" if main => {
                self.started = true;
                self.done = false;
            }
            "Page.frameNavigated" if ev.params["frame"]["parentId"].is_null() => {
                self.started = true;
                self.url = ev.params["frame"]["url"].as_str().map(String::from);
            }
            "Page.lifecycleEvent" if main && ev.params["name"] == "DOMContentLoaded" => self.done |= self.started,
            "Page.domContentEventFired" => self.done |= self.started,
            "Page.frameStoppedLoading" if main => self.done |= self.started,
            "Page.navigatedWithinDocument" if main => {
                self.started = true;
                self.done = true;
            }
            _ => {}
        }
    }
}

/// Un onglet piloté : session CDP + cadre principal.
pub struct Tab {
    cdp: Arc<Cdp>,
    sid: String,
    frame: String,
    tid: String,
}

/// Un onglet et son cache d'éléments : de quoi exécuter `act` (onglet principal ou tâche parallèle).
pub struct Page {
    tab: Tab,
    cache: Cache,
}

impl std::ops::Deref for Page {
    type Target = Tab;
    fn deref(&self) -> &Tab {
        &self.tab
    }
}

pub struct Engine {
    br: Browser,
    page: Page,
    opts: Options,
    /// Onglets déjà équipés, prêts pour les lectures parallèles.
    spare: Arc<std::sync::Mutex<Vec<Tab>>>,
}

const SPARE_TABS: usize = 6;

impl std::ops::Deref for Engine {
    type Target = Page;
    fn deref(&self) -> &Page {
        &self.page
    }
}

impl std::ops::DerefMut for Engine {
    fn deref_mut(&mut self) -> &mut Page {
        &mut self.page
    }
}

/// Nombre d'onglets de page déjà ouverts.
async fn existing_tabs(cdp: &Arc<Cdp>) -> usize {
    cdp.call("Target.getTargets", json!({}), None)
        .await
        .ok()
        .and_then(|t| t["targetInfos"].as_array().map(|a| a.iter().filter(|t| t["type"] == "page").count()))
        .unwrap_or(0)
}

fn is_transient(e: &anyhow::Error) -> bool {
    let m = e.to_string();
    ["context was destroyed", "Cannot find context", "Inspected target navigated", "Cannot find default execution context"]
        .iter()
        .any(|p| m.contains(p))
}

/// Opération d'une action (celle de l'étape enveloppée pour une étape facultative).
fn op_of(a: &Value) -> Result<(&str, &Value)> {
    match a.as_object().and_then(|o| o.iter().next()) {
        Some((k, v)) if k == "opt" && v.is_object() => op_of(v),
        Some((k, v)) => Ok((k.as_str(), v)),
        None => Err(anyhow!("action invalide : {a}")),
    }
}

/// Étape facultative (`click? …`) : une cible absente ne l'arrête pas.
fn is_opt(a: &Value) -> bool {
    a.get("opt").is_some_and(Value::is_object)
}

fn id_arg(s: &str) -> Result<u32> {
    s.trim().trim_start_matches('[').trim_end_matches(']').parse().map_err(|_| anyhow!("identifiant attendu, reçu « {s} »"))
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    for q in ['"', '\'', '«'] {
        let close = if q == '«' { '»' } else { q };
        if s.len() >= 2 && s.starts_with(q) && s.ends_with(close) {
            return s[q.len_utf8()..s.len() - close.len_utf8()].trim().to_string();
        }
    }
    s.to_string()
}

/// Texte à saisir : entre guillemets, les espaces de début et de fin sont voulus et gardés.
fn unquote_text(s: &str) -> String {
    let s = s.trim();
    for q in ['"', '\'', '«'] {
        let close = if q == '«' { '»' } else { q };
        if s.chars().count() >= 2 && s.starts_with(q) && s.ends_with(close) {
            let inner = &s[q.len_utf8()..s.len() - close.len_utf8()];
            // « texte » : l'espace typographique après « et avant » n'est pas du contenu.
            return if q == '«' { inner.trim().to_string() } else { inner.to_string() };
        }
    }
    s.to_string()
}

/// Cible : `3`, `[3]`, `"Ajouter au panier"`, `"Ajouter au panier"#2`. Renvoie (cible, reste).
fn parse_target(rest: &str) -> Result<(Value, &str)> {
    let rest = rest.trim_start();
    for (open, close) in [('"', '"'), ('«', '»'), ('\'', '\'')] {
        if let Some(r) = rest.strip_prefix(open) {
            let end = r.find(close).ok_or_else(|| anyhow!("guillemet non fermé : {rest}"))?;
            let label = r[..end].trim();
            let mut after = &r[end + close.len_utf8()..];
            let mut t = json!({ "l": label });
            if let Some(a) = after.strip_prefix('#') {
                let digits: String = a.chars().take_while(char::is_ascii_digit).collect();
                t["n"] = json!(digits.parse::<u32>().map_err(|_| anyhow!("#n attendu après la cible"))?);
                after = &a[digits.len()..];
            }
            return Ok((t, after.trim_start()));
        }
    }
    let (a, b) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    Ok((json!(id_arg(a)?), b.trim_start()))
}

/// Cible seule : un id, un libellé entre guillemets, ou le reste de la ligne comme libellé.
fn parse_lone_target(rest: &str) -> Result<Value> {
    match parse_target(rest) {
        Ok((t, r)) if r.is_empty() => Ok(t),
        _ if !rest.trim().is_empty() => Ok(json!({ "l": unquote(rest) })),
        _ => bail!("cible manquante"),
    }
}

/// Mini-DSL : `click 3`, `click "Ajouter au panier"#2`, `fill "Rechercher" chaussures`, `press Enter`…
pub fn parse_action(v: Value) -> Result<Value> {
    let Value::String(s) = v else { return Ok(v) };
    let s = s.trim();
    let (op, rest) = s.split_once(char::is_whitespace).unwrap_or((s, ""));
    let rest = rest.trim();
    let op = op.to_lowercase();
    // `click? "Fermer"` : étape facultative, ignorée si sa cible est absente.
    let (op, opt) = match op.strip_suffix('?') {
        Some(o) => (o.to_string(), true),
        None => (op, false),
    };
    let a = match op.as_str() {
        "click" | "hover" | "focus" | "clear" | "submit" | "mouse" => json!({ op: parse_lone_target(rest)? }),
        "fill" | "type" | "select" => {
            let (t, text) = parse_target(rest).map_err(|_| anyhow!("{op} : cible attendue (id ou \"libellé\") avant le texte"))?;
            json!({ op: [t, unquote_text(text)] })
        }
        "check" | "uncheck" => json!({ "check": [parse_lone_target(rest)?, op == "check"] }),
        "press" | "key" => match parse_target(rest) {
            Ok((t, k)) if !k.is_empty() => json!({ "press": [t, k.trim()] }),
            _ => json!({ "press": rest }),
        },
        "scroll" => match parse_target(rest) {
            Ok((t, r)) if r.is_empty() => json!({ "scroll": t }),
            _ => json!({ "scroll": if rest.is_empty() { "down" } else { rest } }),
        },
        "goto" | "open" => json!({ "goto": rest }),
        "back" | "forward" => json!({ op: true }),
        "wait" => match rest.parse::<u64>() {
            Ok(ms) => json!({ "wait": ms }),
            Err(_) => json!({ "wait_for": unquote(rest) }),
        },
        "wait_for" => json!({ "wait_for": unquote(rest) }),
        "text" | "read" => match rest.parse::<u64>() {
            Ok(n) => json!({ "text": { "max": n } }),
            Err(_) if rest.is_empty() => json!({ "text": { "max": 3000 } }),
            Err(_) => match parse_target(rest) {
                Ok((t, r)) if r.is_empty() && t.is_number() => json!({ "text": { "id": t } }),
                _ => json!({ "text": { "selector": unquote(rest) } }),
            },
        },
        "eval" | "js" => json!({ "eval": rest }),
        // `pages "Suivant" 5` · `pages scroll 10` : parcourt la pagination et collecte les items.
        "pages" | "paginate" => {
            let (t, n) = if rest.starts_with("scroll") {
                (json!("scroll"), rest.trim_start_matches("scroll").trim())
            } else {
                parse_target(rest).map_err(|_| anyhow!("pages : \"libellé du bouton suivant\" ou scroll, puis un nombre"))?
            };
            let n = n.trim().parse::<u64>().unwrap_or(5).clamp(1, 50);
            json!({ "pages": [t, n] })
        }
        // `items` · `items mot` : seulement les items de liste (produits, résultats, lignes).
        "items" | "list" => json!({ "items": rest }),
        _ => bail!("action inconnue : « {s} »"),
    };
    Ok(if opt { json!({ "opt": a }) } else { a })
}

/// Après une navigation : une action qui vise un libellé attend sa cible toute seule ;
/// les autres (lecture, touche, défilement, JS) ont besoin d'une page stable.
fn needs_settle(a: &Value) -> bool {
    !matches!(op_of(a).map(|x| x.0), Ok("click" | "hover" | "focus" | "fill" | "clear" | "select" | "check" | "submit" | "type" | "mouse" | "goto"))
}

/// L'action vise-t-elle un id numérique (donc lié à la page courante) ?
fn uses_id(a: &Value) -> bool {
    let Ok((op, v)) = op_of(a) else { return false };
    if matches!(op, "goto" | "back" | "forward" | "wait" | "wait_for" | "eval") {
        return false;
    }
    let t = match v {
        Value::Array(x) => x.first().cloned().unwrap_or(Value::Null),
        Value::Object(o) => o.get("id").cloned().unwrap_or(Value::Null),
        x => x.clone(),
    };
    t.is_number() || t.as_str().map(|s| s.chars().all(|c| c.is_ascii_digit()) && !s.is_empty()).unwrap_or(false)
}

fn arg_str(x: &Value) -> String {
    match x {
        Value::Object(o) if o.contains_key("l") => {
            let mut s = format!("\"{}\"", o["l"].as_str().unwrap_or(""));
            if let Some(n) = o.get("n") {
                s.push_str(&format!("#{n}"));
            }
            s
        }
        x => x.to_string(),
    }
}

fn describe_action(a: &Value) -> String {
    if is_opt(a) {
        let d = describe_action(&a["opt"]);
        return match d.split_once(' ') {
            Some((o, r)) => format!("{o}? {r}"),
            None => format!("{d}?"),
        };
    }
    let Ok((op, v)) = op_of(a) else { return a.to_string() };
    let args = match v {
        Value::Array(xs) => xs.iter().map(arg_str).collect::<Vec<_>>().join(" "),
        Value::Object(o) if o.contains_key("l") => arg_str(v),
        Value::Bool(true) => String::new(),
        Value::String(s) if s.len() > 60 => format!("\"{}…\"", s.chars().take(57).collect::<String>()),
        x => x.to_string(),
    };
    format!("{op} {args}").trim().to_string()
}

/// Ligne de résultat d'une action : cible résolue (`→ [11]`), valeur, ou texte lu.
fn result_line(a: &Value, v: &Value) -> Option<String> {
    let (at, val) = match v {
        Value::Null => return None,
        Value::Object(o) if o.contains_key("at") => (o.get("at").and_then(Value::as_u64), o.get("v").cloned().unwrap_or(Value::Null)),
        x => (None, x.clone()),
    };
    let mut s = format!("  {}", describe_action(a));
    if let Some(id) = at {
        s.push_str(&format!(" → [{id}]"));
    }
    if is_opt(a) && val.get("absent").is_some() {
        s.push_str(" → absent, ignoré");
        return Some(s);
    }
    match (op_of(a).map(|x| x.0).unwrap_or(""), &val) {
        ("text", Value::String(t)) => s.push_str(&format!(" :\n{t}")),
        (_, Value::Null) => {}
        (_, x) => s.push_str(&format!(" → {x}")),
    }
    Some(s)
}

struct KeyDef {
    key: String,
    code: String,
    vk: i64,
    text: Option<String>,
}

fn key_def(name: &str) -> KeyDef {
    let k = |key: &str, vk: i64, text: Option<&str>| KeyDef { key: key.into(), code: key.into(), vk, text: text.map(String::from) };
    match name.to_lowercase().as_str() {
        "enter" | "return" => k("Enter", 13, Some("\r")),
        "tab" => k("Tab", 9, None),
        "escape" | "esc" => k("Escape", 27, None),
        "backspace" => k("Backspace", 8, None),
        "delete" | "suppr" => k("Delete", 46, None),
        "space" | "espace" => KeyDef { key: " ".into(), code: "Space".into(), vk: 32, text: Some(" ".into()) },
        "arrowdown" | "down" => k("ArrowDown", 40, None),
        "arrowup" | "up" => k("ArrowUp", 38, None),
        "arrowleft" | "left" => k("ArrowLeft", 37, None),
        "arrowright" | "right" => k("ArrowRight", 39, None),
        "pagedown" => k("PageDown", 34, None),
        "pageup" => k("PageUp", 33, None),
        "home" => k("Home", 36, None),
        "end" => k("End", 35, None),
        "insert" => k("Insert", 45, None),
        "contextmenu" | "menu" => k("ContextMenu", 93, None),
        f if f.len() >= 2 && f.len() <= 3 && f.starts_with('f') && f[1..].parse::<u8>().map(|n| (1..=24).contains(&n)).unwrap_or(false) => {
            let n: i64 = f[1..].parse().unwrap_or(1);
            k(&format!("F{n}"), 111 + n, None)
        }
        // Nom de touche de plusieurs caractères inconnu (« Shift », « CapsLock »…) : touche nommée, jamais du texte.
        _ if name.chars().count() > 1 => KeyDef { key: name.into(), code: name.into(), vk: 0, text: None },
        _ => {
            let c = name.chars().next().unwrap_or(' ');
            let up = c.to_ascii_uppercase();
            KeyDef {
                key: name.into(),
                code: if up.is_ascii_alphabetic() { format!("Key{up}") } else { String::new() },
                vk: up as i64,
                text: Some(name.into()),
            }
        }
    }
}

impl Tab {
    /// Ouvre (ou reprend) un onglet et l'équipe : agent injecté, filtrage, événements de navigation.
    pub async fn open(cdp: Arc<Cdp>, opts: &Options, existing: Option<String>) -> Result<Tab> {
        Self::open_with(cdp, opts, existing, false).await
    }

    /// Onglet de lecture jetable : jamais affiché ni rendu tout seul (pas de frames pendant le chargement),
    /// JS de la page coupé, et page masquée dès le début du document : la seule mise en page sera
    /// celle du texte lu (voir `read` dans agent.js). L'agent est injecté au moment de la lecture.
    pub async fn reader(cdp: Arc<Cdp>, opts: &Options) -> Result<Tab> {
        let t = Self::open_with(cdp, opts, None, true).await?;
        tokio::try_join!(
            t.send("Emulation.setScriptExecutionDisabled", json!({ "value": true })),
            t.send("Page.addScriptToEvaluateOnNewDocument", json!({ "source": HIDE_JS, "runImmediately": true })),
        )?;
        Ok(t)
    }

    async fn open_with(cdp: Arc<Cdp>, opts: &Options, existing: Option<String>, background: bool) -> Result<Tab> {
        let tid = match existing {
            Some(t) => t,
            None => {
                let r = if background {
                    // Frames pilotées par CDP : headless-shell seulement ; sinon onglet d'arrière-plan simple.
                    match cdp.call("Target.createTarget", json!({ "url": "about:blank", "background": true, "enableBeginFrameControl": true }), None).await {
                        Ok(r) => r,
                        Err(_) => cdp.call("Target.createTarget", json!({ "url": "about:blank", "background": true }), None).await?,
                    }
                } else if opts.headful && existing_tabs(&cdp).await > 0 {
                    // Fenêtre visible : un onglet caché n'affiche aucune frame (l'attente de rendu
                    // traînerait) ; chaque onglet supplémentaire a donc sa propre fenêtre.
                    cdp.call("Target.createTarget", json!({ "url": "about:blank", "newWindow": true }), None).await?
                } else {
                    cdp.call("Target.createTarget", json!({ "url": "about:blank" }), None).await?
                };
                r["targetId"].as_str().ok_or_else(|| anyhow!("création d'onglet impossible"))?.to_string()
            }
        };
        let sid = cdp.call("Target.attachToTarget", json!({ "targetId": tid, "flatten": true }), None).await?["sessionId"]
            .as_str()
            .ok_or_else(|| anyhow!("attachement impossible"))?
            .to_string();

        let s = Some(sid.as_str());
        let mut setup = vec![
            cdp.call("Page.enable", json!({}), s),
            cdp.call("Page.setLifecycleEventsEnabled", json!({ "enabled": true }), s),
            cdp.call("Emulation.setFocusEmulationEnabled", json!({ "enabled": true }), s),
            cdp.call("Emulation.setEmulatedMedia", json!({ "features": [{ "name": "prefers-reduced-motion", "value": "reduce" }] }), s),
        ];
        if !background {
            setup.push(cdp.call("Page.addScriptToEvaluateOnNewDocument", json!({ "source": agent_js(), "runImmediately": true }), s));
        }
        if opts.block {
            let mut patterns: Vec<Value> = BLOCKED_TYPES.iter().map(|t| json!({ "urlPattern": "*", "resourceType": t })).collect();
            if opts.block_css {
                patterns.push(json!({ "urlPattern": "*", "resourceType": "Stylesheet" }));
            }
            // Ancré sur le nom d'hôte : le domaine lui-même ou un sous-domaine (pas `socialmedia.network`
            // pour `media.net`, ni une adresse qui contient ce texte dans son chemin).
            for d in AD_DOMAINS {
                let (host, path) = d.split_once('/').unwrap_or((d, ""));
                for h in [host.to_string(), format!("*.{host}")] {
                    patterns.push(json!({ "urlPattern": format!("*://{h}/{path}*") }));
                    patterns.push(json!({ "urlPattern": format!("*://{h}:*/{path}*") }));
                }
            }
            setup.push(cdp.call("Fetch.enable", json!({ "patterns": patterns }), s));
        }
        try_join_all(setup).await?;

        let tree = cdp.call("Page.getFrameTree", json!({}), s).await?;
        let frame = tree["frameTree"]["frame"]["id"].as_str().unwrap_or(&tid).to_string();
        Ok(Tab { cdp, sid, frame, tid })
    }

    /// Onglet de lecture : attend les feuilles de style (le texte lu en dépend : éléments masqués,
    /// `text-transform`…). Fin : plus aucune feuille en attente, ou événement `load` (qui couvre aussi
    /// les feuilles en échec), ou 3 s.
    async fn wait_css(&self, rx: &mut Receiver<Arc<Event>>) -> Result<()> {
        const PENDING: &str = "[...document.querySelectorAll('link[rel~=stylesheet]')].filter((l)=>!l.sheet&&!l.disabled&&(!l.media||matchMedia(l.media).matches)).length";
        let end = tokio::time::Instant::now() + Duration::from_secs(3);
        loop {
            if self.eval(PENDING, false).await?.as_u64().unwrap_or(0) == 0 {
                return Ok(());
            }
            // Prochain événement de la page (ou 5 ms), puis nouvelle vérification.
            let tick = (tokio::time::Instant::now() + Duration::from_millis(5)).min(end);
            loop {
                match tokio::time::timeout_at(tick, rx.recv()).await {
                    Err(_) => break,
                    Ok(Ok(ev)) if ev.session.as_deref() == Some(&self.sid) => {
                        let load = ev.method == "Page.loadEventFired"
                            || (ev.method == "Page.lifecycleEvent" && ev.params["name"] == "load" && ev.params["frameId"] == self.frame.as_str());
                        if load {
                            return Ok(());
                        }
                    }
                    Ok(Ok(_)) | Ok(Err(RecvError::Lagged(_))) => {}
                    Ok(Err(RecvError::Closed)) => bail!("connexion CDP fermée"),
                }
            }
            if tokio::time::Instant::now() >= end {
                return Ok(());
            }
        }
    }

    async fn close(&self) {
        let _ = self.cdp.call("Target.closeTarget", json!({ "targetId": self.tid }), None).await;
    }

    fn cdp(&self) -> &Arc<Cdp> {
        &self.cdp
    }

    async fn send(&self, method: &str, params: Value) -> Result<Value> {
        self.cdp().call(method, params, Some(&self.sid)).await
    }

    async fn eval(&self, expr: &str, await_promise: bool) -> Result<Value> {
        let r = self
            .send("Runtime.evaluate", json!({
                "expression": expr, "returnByValue": true, "awaitPromise": await_promise, "userGesture": true,
            }))
            .await?;
        if let Some(ex) = r.get("exceptionDetails") {
            let msg = ex["exception"]["description"].as_str().or(ex["text"].as_str()).unwrap_or("erreur JS");
            let first = msg.lines().next().unwrap_or(msg);
            bail!("{}", first.trim_start_matches("Error: "));
        }
        Ok(r["result"].get("value").cloned().unwrap_or(Value::Null))
    }

    /// Appelle l'agent injecté ; le réinjecte s'il manque. `retry` seulement pour les appels idempotents.
    async fn agent(&self, call: &str, await_promise: bool, retry: bool) -> Result<Value> {
        Ok(serde_json::from_str(&self.agent_raw(call, await_promise, retry).await?)?)
    }

    /// Comme `agent`, mais renvoie le JSON brut (décodé de la sortie compacte de l'agent).
    async fn agent_raw(&self, call: &str, await_promise: bool, retry: bool) -> Result<String> {
        let expr = format!("window.__domlite?window.__domlite.out(window.__domlite.{call}):'__DL_MISSING__'");
        let mut attempt = 0;
        loop {
            attempt += 1;
            match self.eval(&expr, await_promise).await {
                Ok(Value::String(s)) if s == "__DL_MISSING__" => {
                    if trace_on() { eprintln!("    agent absent → réinjection ({call:.30})"); }
                    if attempt > 3 {
                        bail!("agent non injectable dans cette page");
                    }
                    let _ = self.eval(agent_js(), false).await;
                }
                Ok(Value::String(s)) => return unpack(&s),
                Ok(v) => return Ok(v.to_string()),
                Err(e) if retry && attempt < 60 && is_transient(&e) => {
                    if trace_on() { eprintln!("    agent : {e} → nouvel essai dans 50 ms ({call:.30})"); }
                    tokio::time::sleep(Duration::from_millis(50)).await
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Lit les événements CDP : attend la fin d'une navigation si elle a démarré
    /// (ou démarre pendant `grace`).
    async fn nav_pump(&self, rx: &mut Receiver<Arc<Event>>, nw: &mut NavWatch, grace: Duration) -> Result<()> {
        let t0 = tokio::time::Instant::now();
        let (grace_end, hard_end) = (t0 + grace, t0 + NAV_TIMEOUT);
        while !nw.done {
            let deadline = if nw.started { hard_end } else { grace_end };
            match tokio::time::timeout_at(deadline, rx.recv()).await {
                Err(_) => break,
                Ok(Ok(ev)) => nw.feed(&ev, &self.sid, &self.frame),
                Ok(Err(RecvError::Lagged(_))) => continue,
                Ok(Err(RecvError::Closed)) => bail!("connexion CDP fermée"),
            }
        }
        Ok(())
    }

    async fn navigate(&self, url: &str) -> Result<()> {
        let url = url.trim();
        let url = if url.contains("://") || url.starts_with("about:") || url.starts_with("data:") {
            url.to_string()
        } else {
            format!("https://{url}")
        };
        let mut rx = self.cdp().subscribe();
        let tn = Instant::now();
        // Serveur qui ne répond jamais : Page.navigate ne revient qu'avec la réponse. On arrête le chargement
        // au bout de NAV_TIMEOUT (sinon le délai CDP de 60 s, et `read` attendait la plus lente des pages).
        let mut retried = false;
        let r = loop {
            let r = match tokio::time::timeout(NAV_TIMEOUT, self.send("Page.navigate", json!({ "url": url }))).await {
                Ok(r) => r?,
                Err(_) => {
                    let _ = self.send("Page.stopLoading", json!({})).await;
                    bail!("navigation vers {url} : pas de réponse du serveur après {} s", NAV_TIMEOUT.as_secs());
                }
            };
            if trace_on() { eprintln!("    Page.navigate → réponse {:.1} ms", tn.elapsed().as_secs_f64() * 1000.0); }
            match r.get("errorText").and_then(Value::as_str) {
                // Navigation annulée par une redirection en JS de la page précédente (défi anti-robot de
                // Booking : `location = …` arrive pendant notre navigation) : on l'arrête et on recommence une fois.
                Some("net::ERR_ABORTED") if !retried => {
                    retried = true;
                    let _ = self.send("Page.stopLoading", json!({})).await;
                }
                Some(e) if !e.is_empty() => bail!("navigation vers {url} échouée : {e}"),
                _ => break r,
            }
        };
        let mut nw = NavWatch { started: true, done: r.get("loaderId").is_none(), url: None };
        self.nav_pump(&mut rx, &mut nw, Duration::ZERO).await
    }

    async fn is_blank(&self) -> bool {
        // Une page en erreur HTTP (défi Cloudflare 403/429 qui ne se résout pas sans interface) est définitive :
        // pas d'attente. Le défi de Booking, lui, répond 2xx avant de rediriger.
        // Seulement pour une page web : `about:blank`, `data:`… sont vides par nature (5 s d'attente sinon).
        const JS: &str = "(() => { if (!/^https?:$/.test(location.protocol)) return false; \
                          const n = performance.getEntriesByType('navigation')[0]; if (n && n.responseStatus >= 400) return false; \
                          return !document.body || !(document.body.innerText || '').trim(); })()";
        matches!(self.eval(JS, false).await, Ok(Value::Bool(true)))
    }

    async fn settle(&self, quiet: u64, max: u64) {
        let call = if trace_on() { format!("_trace(1)||window.__domlite.settle({quiet},{max})") } else { format!("settle({quiet},{max})") };
        let r = self.agent(&call, true, true).await;
        if trace_on() {
            eprintln!("    settle → {}", r.map(|v| v.to_string()).unwrap_or_else(|e| e.to_string()));
        }
    }

}

impl Engine {
    pub async fn launch(opts: Options) -> Result<Self> {
        let br = browser::launch(&opts).await?;
        let cdp = br.cdp.clone();
        let targets = cdp.call("Target.getTargets", json!({}), None).await?;
        let existing = targets["targetInfos"]
            .as_array()
            .and_then(|a| a.iter().find(|t| t["type"] == "page"))
            .and_then(|t| t["targetId"].as_str())
            .map(String::from);
        let tab = Tab::open(cdp, &opts, existing).await?;
        let e = Self { br, page: Page { tab, cache: Cache::default() }, opts, spare: Arc::new(std::sync::Mutex::new(vec![])) };
        e.refill(SPARE_TABS);
        Ok(e)
    }

    pub fn is_dead(&self) -> bool {
        self.br.cdp.closed.load(Ordering::Relaxed)
    }

}

impl Page {
    async fn diff(&mut self, full: bool) -> Result<String> {
        let mut t = Instant::now();
        // L'index voyage en chaîne JSON : bien plus rapide que la sérialisation objet par objet de CDP.
        let epoch = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64() * 1000.0;
        let tsend = epoch();
        let raw = self.agent_raw(&format!("observeJson({full},{})", trace_on()), false, true).await?;
        let trecv = epoch();
        let mut d: Diff = serde_json::from_str(&raw)?;
        if trace_on() {
            eprintln!("    observe : aller {:.1} · mise en page {} · js {} ms · retour {:.1} · {} nœuds · {} o", d.tin - tsend, d.lay, d.js, trecv - d.tout, d.add.len(), raw.len());
        }
        lap(&mut t, "observe");
        if !d.full && d.doc != self.cache.doc {
            // Autre document (retour arrière via bfcache…) : on repart d'un index complet.
            let raw = self.agent_raw("observeJson(true)", false, true).await?;
            d = serde_json::from_str(&raw)?;
        }
        let r = self.cache.apply(d, BUDGET);
        lap(&mut t, "apply");
        Ok(r)
    }

    // ------------------------------------------------------------ outils publics

    pub async fn goto(&mut self, url: &str) -> Result<String> {
        let t0 = Instant::now();
        let b0 = self.cdp().blocked.load(Ordering::Relaxed);
        let mut t = Instant::now();
        self.navigate(url).await?;
        lap(&mut t, "navigate");
        self.settle(20, 1500).await;
        lap(&mut t, "settle");
        let mut view = self.diff(true).await?;
        lap(&mut t, "scan");
        // Page vide (sans élément ni texte) : défi anti-robot qui redirige en JS (Booking), rendu tardif.
        // On attend un contenu ou une navigation, BLANK_WAIT au plus, puis on relit la page.
        if self.cache.nodes.is_empty() && self.is_blank().await {
            let mut rx = self.cdp().subscribe();
            let _ = self.agent(&format!("blank({})", BLANK_WAIT.as_millis()), true, false).await;
            let mut nw = NavWatch::default();
            while let Ok(ev) = rx.try_recv() { nw.feed(&ev, &self.sid, &self.frame); }
            if nw.started { self.nav_pump(&mut rx, &mut nw, Duration::ZERO).await?; }
            self.settle(20, 1500).await;
            view = self.diff(true).await?;
            lap(&mut t, "vide");
        }
        // Page sans élément interactif (réponse JSON, texte brut, page d'erreur) : son contenu, sinon rien à lire.
        if self.cache.nodes.is_empty() {
            if let Ok(Value::String(txt)) = self.agent(&format!("text({})", json!({ "max": 1500 })), false, true).await {
                if !txt.trim().is_empty() {
                    view.push_str("\ncontenu :\n");
                    view.push_str(&txt);
                }
            }
        }
        Ok(format!(
            "{view}\n({} éléments · {} ressources bloquées · {} ms)",
            self.cache.nodes.len(),
            self.cdp().blocked.load(Ordering::Relaxed) - b0,
            t0.elapsed().as_millis()
        ))
    }

}

impl Engine {
    /// Prépare `n` onglets en arrière-plan.
    fn refill(&self, n: usize) {
        for _ in 0..n {
            let (cdp, opts, spare) = (self.br.cdp.clone(), self.opts.clone(), self.spare.clone());
            tokio::spawn(async move {
                if let Ok(t) = Tab::reader(cdp, &opts).await {
                    spare.lock().unwrap().push(t);
                }
            });
        }
    }

    /// Lit plusieurs pages en parallèle (un onglet chacune) et renvoie leur texte principal.
    pub async fn read_many(&self, urls: &[String], max: u64) -> Result<String> {
        let t0 = Instant::now();
        let cdp = self.br.cdp.clone();
        let mut ready: Vec<Tab> = {
            let mut sp = self.spare.lock().unwrap();
            let k = sp.len().min(urls.len());
            sp.drain(..k).collect()
        };
        let jobs = urls.iter().map(|u| {
            let cdp = cdp.clone();
            let opts = self.opts.clone();
            let pre = ready.pop();
            async move {
                let tab = match pre {
                    Some(t) => t,
                    None => Tab::reader(cdp.clone(), &opts).await?,
                };
                let r = async {
                    // Lecture sans JS de la page (contenu rendu côté serveur : plus rapide, rien ne bouge) ;
                    // si la page est quasi vide (application JS), on recharge avec JS.
                    let mut tl = Instant::now();
                    let mut rx = tab.cdp().subscribe();
                    tab.navigate(u).await?;
                    if !opts.block_css {
                        tab.wait_css(&mut rx).await?;
                    }
                    let t_nav = tl.elapsed().as_secs_f64() * 1000.0;
                    tl = Instant::now();
                    // Agent + lecture en un seul aller-retour (l'agent ne s'installe qu'une fois).
                    let call = format!("{};window.__domlite.out(window.__domlite.read({}))", agent_js(), json!({ "max": max }));
                    let raw = tab.eval(&call, false).await?;
                    let mut v: Value = serde_json::from_str(&unpack(raw.as_str().unwrap_or("null"))?)?;
                    if trace_on() {
                        eprintln!("    read {u} : nav {t_nav:.1} · lecture {:.1} (js {})", tl.elapsed().as_secs_f64() * 1000.0, v[2]);
                    }
                    if v[1].as_str().map(|t| t.len() < 200).unwrap_or(true) {
                        // Application JS : onglet ordinaire (rendu normal, agent dès le début du document).
                        let js = Tab::open(cdp, &opts, None).await?;
                        let r = async {
                            js.navigate(u).await?;
                            js.settle(20, 1500).await;
                            js.agent(&format!("read({})", json!({ "max": max })), false, true).await
                        }
                        .await;
                        js.close().await;
                        v = r?;
                    }
                    let title = v[0].as_str().unwrap_or_default();
                    Ok::<_, anyhow::Error>(format!("## {title}\n{}", v[1].as_str().unwrap_or_default()))
                }
                .await;
                tab.close().await;
                r
            }
        });
        let results = futures_util::future::join_all(jobs).await;
        self.refill(urls.len().min(SPARE_TABS));
        let mut out = format!("{} pages lues en parallèle · {} ms", urls.len(), t0.elapsed().as_millis());
        for (u, r) in urls.iter().zip(results) {
            match r {
                Ok(t) => out.push_str(&format!("\n\n### {u}\n{t}")),
                Err(e) => out.push_str(&format!("\n\n### {u}\n✗ {e}")),
            }
        }
        Ok(out)
    }


    /// Plusieurs tâches indépendantes en UN appel, en parallèle : la 1re dans l'onglet principal
    /// (sa page reste ouverte pour la suite), les autres chacune dans un onglet neuf, fermé à la fin.
    pub async fn act_tasks(&mut self, tasks: Vec<Vec<Value>>, quiet: u64) -> Result<String> {
        let t0 = Instant::now();
        if tasks.len() < 2 || tasks.len() > 8 {
            bail!("tasks : de 2 à 8 listes d'actions");
        }
        for (k, t) in tasks.iter().enumerate().skip(1) {
            let first = t.first().cloned().map(parse_action).transpose()?;
            if !matches!(first.as_ref().map(op_of), Some(Ok(("goto", _)))) {
                bail!("tasks : la tâche {} doit commencer par goto (elle s'ouvre dans un onglet neuf)", k + 1);
            }
        }
        let (cdp, opts) = (self.br.cdp.clone(), self.opts.clone());
        let others = tasks[1..].iter().cloned().map(|acts| {
            let (cdp, opts) = (cdp.clone(), opts.clone());
            async move {
                let tab = Tab::open(cdp, &opts, None).await?;
                let mut p = Page { tab, cache: Cache::default() };
                let r = p.act(acts, quiet).await;
                p.tab.close().await;
                r
            }
        });
        let first = tasks[0].clone();
        let (r0, rs) = tokio::join!(self.page.act(first, quiet), futures_util::future::join_all(others));
        let all: Vec<Result<String>> = std::iter::once(r0).chain(rs).collect();
        let ok = all.iter().filter(|r| matches!(r, Ok(o) if o.starts_with('✓'))).count();
        let mut out = format!("{ok}/{} tâches réussies en parallèle · {} ms", all.len(), t0.elapsed().as_millis());
        for (k, r) in all.into_iter().enumerate() {
            let body = match r {
                Ok(o) => o,
                Err(e) => format!("✗ {e}"),
            };
            out.push_str(&format!("\n\n## tâche {}{}\n{body}", k + 1, if k == 0 { " (onglet principal)" } else { "" }));
        }
        Ok(out)
    }
}

impl Page {
    pub async fn observe(&mut self) -> Result<String> {
        self.diff(false).await
    }

    pub async fn index(&mut self, filter: Option<&str>, limit: Option<usize>, refresh: bool) -> Result<String> {
        if refresh || self.cache.doc.is_empty() {
            self.diff(false).await?;
        }
        Ok(self.cache.render(filter, limit.unwrap_or(if filter.is_some() { usize::MAX } else { BUDGET })))
    }

    pub async fn text(&mut self, args: &Value) -> Result<String> {
        let v = self.agent(&format!("text({args})"), false, true).await?;
        Ok(v.as_str().unwrap_or_default().to_string())
    }

    /// Réponses JSON capturées (fetch / XHR) : les données brutes derrière la page.
    pub async fn net(&self, args: &Value) -> Result<String> {
        let v = self.agent(&format!("net({args})"), false, true).await?;
        let items = v.as_array().cloned().unwrap_or_default();
        if items.is_empty() {
            return Ok("(aucune réponse JSON capturée sur cette page)".into());
        }
        Ok(items
            .iter()
            .map(|x| format!("### {} · HTTP {} · {} o\n{}", x["url"].as_str().unwrap_or(""), x["status"], x["size"], x["json"].as_str().unwrap_or("")))
            .collect::<Vec<_>>()
            .join("\n\n"))
    }

    pub async fn eval_value(&self, expr: &str) -> Result<Value> {
        self.eval(expr, true).await
    }

    async fn key(&self, combo: &str) -> Result<()> {
        let parts: Vec<&str> = combo.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
        let (name, mods) = parts.split_last().ok_or_else(|| anyhow!("touche vide"))?;
        let mut m = 0;
        for p in mods {
            m |= match p.to_lowercase().as_str() {
                "alt" => 1,
                "ctrl" | "control" => 2,
                "meta" | "cmd" => 4,
                "shift" => 8,
                _ => bail!("modificateur inconnu : {p}"),
            };
        }
        let k = key_def(name);
        let text = if m & 7 != 0 { None } else { k.text.clone() };
        let mut down = json!({
            "type": if text.is_some() { "keyDown" } else { "rawKeyDown" },
            "key": k.key, "code": k.code, "windowsVirtualKeyCode": k.vk, "modifiers": m,
        });
        if let Some(t) = &text {
            down["text"] = json!(t);
        }
        self.send("Input.dispatchKeyEvent", down).await?;
        self.send("Input.dispatchKeyEvent", json!({
            "type": "keyUp", "key": k.key, "code": k.code, "windowsVirtualKeyCode": k.vk, "modifiers": m,
        }))
        .await?;
        Ok(())
    }

    /// Actions qui passent par CDP (événements « réels ») ou par le navigateur.
    async fn cdp_op(&self, a: &Value) -> Result<Value> {
        let (op, _) = op_of(a)?;
        let input = matches!(op, "press" | "type" | "mouse");
        if input {
            // Suit les timers créés par les gestionnaires d'événements de la page.
            let _ = self.agent("arm()", false, true).await;
        }
        let r = self.cdp_op_inner(a).await;
        if input {
            // L'agent dit si la touche / le clic a lancé une navigation (événement `navigate`).
            if let Ok(Value::String(url)) = self.agent("disarm()", true, false).await {
                return r.map(|_| json!({ "__nav": url }));
            }
        }
        r
    }

    async fn cdp_op_inner(&self, a: &Value) -> Result<Value> {
        let (op, v) = op_of(a)?;
        let arr = |i: usize| v.as_array().and_then(|x| x.get(i));
        match op {
            "goto" => {
                self.navigate(v.as_str().ok_or_else(|| anyhow!("goto : URL attendue"))?).await?;
            }
            "back" | "forward" => {
                let h = self.send("Page.getNavigationHistory", json!({})).await?;
                let idx = h["currentIndex"].as_i64().unwrap_or(0) + if op == "back" { -1 } else { 1 };
                let entry = h["entries"]
                    .as_array()
                    .and_then(|e| e.get(usize::try_from(idx).ok()?))
                    .ok_or_else(|| anyhow!("pas de page {}", if op == "back" { "précédente" } else { "suivante" }))?;
                let mut rx = self.cdp().subscribe();
                self.send("Page.navigateToHistoryEntry", json!({ "entryId": entry["id"] })).await?;
                let mut nw = NavWatch { started: true, done: false, url: None };
                self.nav_pump(&mut rx, &mut nw, Duration::ZERO).await?;
            }
            "wait" => {
                let ms = v.as_u64().unwrap_or(500).min(30_000);
                tokio::time::sleep(Duration::from_millis(ms)).await;
            }
            "eval" => {
                let r = self.eval(v.as_str().unwrap_or_default(), true).await?;
                let s = match r {
                    Value::String(s) => s,
                    x => x.to_string(),
                };
                return Ok(json!(s.chars().take(2000).collect::<String>()));
            }
            "press" => {
                let (target, key) = match v {
                    Value::Array(_) => (arr(0).cloned(), arr(1).and_then(Value::as_str).unwrap_or("Enter")),
                    _ => (None, v.as_str().unwrap_or("Enter")),
                };
                if let Some(t) = target {
                    self.agent(&format!("focus({t})"), true, false).await?;
                }
                self.key(key).await?;
            }
            "type" => {
                let t = arr(0).cloned().ok_or_else(|| anyhow!("type : cible attendue"))?;
                let text = arr(1).and_then(Value::as_str).unwrap_or_default();
                self.agent(&format!("prep({t})"), true, false).await?;
                self.send("Input.insertText", json!({ "text": text })).await?;
            }
            "mouse" => {
                let t = match v {
                    Value::Array(x) => x.first().cloned().unwrap_or(Value::Null),
                    x => x.clone(),
                };
                let p = self.agent(&format!("center({t})"), true, false).await?;
                let (x, y) = (p["x"].as_f64().unwrap_or(0.0), p["y"].as_f64().unwrap_or(0.0));
                for (t, b) in [("mouseMoved", "none"), ("mousePressed", "left"), ("mouseReleased", "left")] {
                    self.send("Input.dispatchMouseEvent", json!({ "type": t, "x": x, "y": y, "button": b, "clickCount": 1 })).await?;
                }
            }
            _ => bail!("action inconnue : {op}"),
        }
        Ok(Value::Null)
    }

    /// Exécute un lot d'actions, attend que la page soit stable, renvoie uniquement les changements.
    /// Suit la pagination (`t` = bouton/lien « suivant », ou "scroll") jusqu'à `n` fois et renvoie
    /// tous les items vus, sans doublons. S'arrête quand le bouton manque ou que rien de neuf n'arrive.
    async fn paginate(&mut self, t: Value, n: u64, quiet: u64) -> Result<String> {
        let key = |l: &str| {
            let mut k = String::new();
            let mut skip = false;
            for c in l.chars() {
                match c {
                    '[' => skip = true,
                    ']' => skip = false,
                    c if !skip => k.push(c),
                    _ => {}
                }
            }
            k
        };
        let mut seen: HashSet<String> = HashSet::new();
        let mut all: Vec<String> = vec![];
        let take = |c: &Cache, seen: &mut HashSet<String>, all: &mut Vec<String>| {
            let mut fresh = 0;
            for l in c.item_lines(None) {
                if seen.insert(key(&l)) {
                    all.push(l);
                    fresh += 1;
                }
            }
            fresh
        };
        take(&self.cache, &mut seen, &mut all);
        let mut done = 1;
        let mut stop = String::new();
        for _ in 1..n {
            let step = if t.as_str() == Some("scroll") {
                json!({ "scroll": "bottom" })
            } else {
                // La page vient d'être stabilisée : si le bouton « suivant » manque, c'est la fin.
                let mut t = t.clone();
                if let Some(o) = t.as_object_mut() {
                    o.insert("w".into(), json!(0));
                }
                json!({ "click": t })
            };
            let r = Box::pin(self.act(vec![step], quiet)).await?;
            if r.starts_with('✗') {
                stop = " · fin : plus de page suivante".into();
                break;
            }
            done += 1;
            if take(&self.cache, &mut seen, &mut all) == 0 {
                stop = " · fin : rien de nouveau".into();
                break;
            }
        }
        if all.is_empty() {
            return Ok(format!("  pages : {done} vue(s), aucun item détecté (utiliser text){stop}"));
        }
        Ok(format!("  pages : {done} vue(s) · {} items{stop}\n{}", all.len(), all.join("\n")))
    }

    pub async fn act(&mut self, actions: Vec<Value>, quiet: u64) -> Result<String> {
        let t0 = Instant::now();
        let actions = actions.into_iter().map(parse_action).collect::<Result<Vec<_>>>()?;
        if actions.is_empty() {
            bail!("aucune action");
        }
        let mut t_act = Instant::now();
        let mut rx = self.cdp().subscribe();
        let mut nw = NavWatch::default();
        let mut lines: Vec<String> = vec![];
        let mut ok = 0usize;
        let mut failed: Option<String> = None;
        let mut nav_note = String::new();
        let mut i = 0;

        while i < actions.len() {
            let (op, arg) = op_of(&actions[i])?;
            if op == "items" || op == "pages" {
                // Ces deux-là lisent l'état du cache : la page doit être stable et le cache à jour.
                self.nav_pump(&mut rx, &mut nw, Duration::ZERO).await?;
                self.settle(quiet, 3000).await;
                self.diff(false).await?;
                let r = if op == "items" {
                    let f = arg.as_str().filter(|x| !x.is_empty());
                    let it = self.cache.item_lines(f);
                    Ok(if it.is_empty() { "  items : aucun".to_string() } else { format!("  items ({}) :\n{}", it.len(), it.join("\n")) })
                } else {
                    let t = arg[0].clone();
                    let n = arg[1].as_u64().unwrap_or(5);
                    self.paginate(t, n, quiet).await
                };
                match r {
                    Ok(l) => {
                        ok += 1;
                        lines.push(l);
                    }
                    Err(e) => {
                        failed = Some(format!("✗ {} : {e}", describe_action(&actions[i])));
                        i += 1;
                        break;
                    }
                }
                i += 1;
                rx = self.cdp().subscribe();
                nw = NavWatch::default();
                continue;
            }
            // Événements des étapes précédentes : périmés (sinon une ancienne fin de chargement
            // ferait croire que la prochaine navigation est déjà terminée).
            while rx.try_recv().is_ok() {}
            nw = NavWatch::default();
            if PAGE_OPS.contains(&op) {
                let mut j = i;
                while j < actions.len() && op_of(&actions[j]).map(|(o, _)| PAGE_OPS.contains(&o)).unwrap_or(false) {
                    j += 1;
                }
                let batch = Value::Array(actions[i..j].to_vec());
                let tsend = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64() * 1000.0;
                let r = match self.agent(&format!("run({batch})"), true, false).await {
                    Ok(r) => r,
                    Err(e) if is_transient(&e) => {
                        // La page a changé de document pendant le lot : on ne sait pas quelles actions ont
                        // abouti. Ne pas les compter comme réussies (sinon « ✓ » sans que rien n'ait été fait).
                        nav_note = " · navigation".into();
                        failed = Some(format!(
                            "✗ la page a changé pendant « {} » : résultat des actions {}..{} inconnu (relancer sur la nouvelle page)",
                            describe_action(&actions[i]),
                            i + 1,
                            j
                        ));
                        i = j;
                        break;
                    }
                    Err(e) => return Err(e),
                };
                if trace_on() {
                    let trecv = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64() * 1000.0;
                    let (tin, tout) = (r["tin"].as_f64().unwrap_or(0.0), r["tout"].as_f64().unwrap_or(0.0));
                    eprintln!("    run {}..{} → js {} · aller {:.1} · js {:.1} · retour {:.1}", i, j, r.get("tm").map(|x| x.to_string()).unwrap_or_default(), tin - tsend, tout - tin, trecv - tout);
                }
                lap(&mut t_act, "run");
                let results = r["results"].as_array().cloned().unwrap_or_default();
                for (k, v) in results.iter().enumerate() {
                    ok += 1;
                    if let Some(l) = result_line(&actions[i + k], v) {
                        lines.push(l);
                    }
                }
                if let Some(err) = r.get("error").filter(|e| !e.is_null()) {
                    let at = i + err["at"].as_u64().unwrap_or(0) as usize;
                    failed = Some(format!("✗ {} : {}", describe_action(&actions[at]), err["msg"].as_str().unwrap_or("?")));
                    i = at + 1;
                    break;
                }
                i += results.len();
                if let Some(url) = r["nav"].as_str() {
                    nav_note = format!(" · navigation → {url}");
                    nw.started = true;
                    self.nav_pump(&mut rx, &mut nw, Duration::ZERO).await?;
                    nw = NavWatch::default();
                    if actions[i..].iter().any(uses_id) {
                        break; // les ids suivants appartenaient à l'ancienne page
                    }
                    if i < actions.len() && needs_settle(&actions[i]) {
                        self.settle(quiet, 1500).await; // cibles par libellé : on continue sur la nouvelle page
                    }
                }
                continue;
            }

            // Une lecture JS après une action attend, comme `text`, que la page ait fini de réagir.
            if op == "eval" && i > 0 {
                self.nav_pump(&mut rx, &mut nw, Duration::ZERO).await?;
                self.settle(quiet, 3000).await;
            }
            let r = self.cdp_op(&actions[i]).await;
            lap(&mut t_act, op);
            match r {
                Ok(v) if v.get("__nav").is_some() => {
                    ok += 1;
                    nav_note = format!(" · navigation → {}", v["__nav"].as_str().unwrap_or(""));
                    nw.started = true;
                    self.nav_pump(&mut rx, &mut nw, Duration::ZERO).await?;
                    nw = NavWatch::default();
                    if actions[i + 1..].iter().any(uses_id) {
                        i += 1;
                        break;
                    }
                    if i + 1 < actions.len() && needs_settle(&actions[i + 1]) {
                        self.settle(quiet, 1500).await;
                    }
                }
                Ok(v) => {
                    ok += 1;
                    if let Some(l) = result_line(&actions[i], &v) {
                        lines.push(l);
                    }
                    if matches!(op, "press" | "type" | "mouse") {
                        // L'agent peut ne pas voir partir la navigation (le document a changé pendant l'appel) :
                        // les événements CDP du cadre principal font foi.
                        loop {
                            match rx.try_recv() {
                                Ok(ev) => nw.feed(&ev, &self.sid, &self.frame),
                                Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => continue,
                                Err(_) => break,
                            }
                        }
                        if nw.started {
                            self.nav_pump(&mut rx, &mut nw, Duration::ZERO).await?;
                            nav_note = match &nw.url {
                                Some(u) => format!(" · navigation → {u}"),
                                None => " · navigation".into(),
                            };
                            nw = NavWatch::default();
                            if actions[i + 1..].iter().any(uses_id) {
                                i += 1;
                                break;
                            }
                            if i + 1 < actions.len() && needs_settle(&actions[i + 1]) {
                                self.settle(quiet, 1500).await;
                            }
                        }
                    }
                    if matches!(op, "goto" | "back" | "forward") && i + 1 < actions.len() && needs_settle(&actions[i + 1]) {
                        self.settle(quiet, 1500).await;
                    }
                }
                Err(_) if is_opt(&actions[i]) => {
                    ok += 1;
                    lines.push(format!("  {} → absent, ignoré", describe_action(&actions[i])));
                }
                Err(e) => {
                    failed = Some(format!("✗ {} : {e}", describe_action(&actions[i])));
                    i += 1;
                    break;
                }
            }
            i += 1;
            if matches!(op, "goto" | "back" | "forward") {
                nav_note = " · navigation".into();
            }
        }
        let skipped = actions.len() - i;

        lap(&mut t_act, "fin");
        // Navigation tardive éventuelle, puis stabilité de la page.
        self.nav_pump(&mut rx, &mut nw, Duration::ZERO).await?;
        if nw.started && nav_note.is_empty() {
            nav_note = " · navigation".into();
        }
        let mut t = Instant::now();
        self.settle(quiet, 3000).await;
        lap(&mut t, "settle");
        let mut nw2 = NavWatch::default();
        self.nav_pump(&mut rx, &mut nw2, Duration::ZERO).await?;
        if nw2.started {
            self.settle(quiet, 3000).await;
        }

        let view = self.diff(false).await?;
        lap(&mut t, "scan");
        // « ✓ » seulement si toutes les actions ont été exécutées : un lot arrêté par une navigation (ids de
        // l'ancienne page) est « ⚠ », sinon `flow_run`, le rejeu sur une liste et l'IA le prenaient pour réussi.
        let mut head = format!(
            "{} {ok}/{} actions{nav_note} · {} ms",
            if failed.is_some() { "✗" } else if i < actions.len() { "⚠" } else { "✓" },
            actions.len(),
            t0.elapsed().as_millis()
        );
        let after_nav = failed.is_none();
        if let Some(f) = failed {
            head.push('\n');
            head.push_str(&f);
        }
        if skipped > 0 {
            let why = if after_nav { " : ids de l'ancienne page, à relancer sur la nouvelle" } else { "" };
            head.push_str(&format!("\n  ({skipped} action(s) non exécutée(s){why})"));
        }
        for l in lines {
            head.push('\n');
            head.push_str(&l);
        }
        Ok(format!("{head}\n{view}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touches_nommees_sans_texte() {
        for (n, key, vk) in [("F5", "F5", 116), ("f12", "F12", 123), ("Insert", "Insert", 45), ("CapsLock", "CapsLock", 0)] {
            let k = key_def(n);
            assert_eq!((k.key.as_str(), k.vk, k.text), (key, vk, None), "{n}");
        }
        assert_eq!(key_def("a").text.as_deref(), Some("a"));
        assert_eq!(key_def("3").text.as_deref(), Some("3"));
        assert_eq!(key_def("Enter").text.as_deref(), Some("\r"));
    }

    #[test]
    fn texte_entre_guillemets_garde_ses_espaces() {
        let a = parse_action(json!("fill \"Message\" \"  deux \"")).unwrap();
        assert_eq!(a, json!({ "fill": [{ "l": "Message" }, "  deux "] }));
        let a = parse_action(json!("type 3 « bonjour »")).unwrap();
        assert_eq!(a, json!({ "type": [3, "bonjour"] }));
        let a = parse_action(json!("fill 3 sans guillemets ")).unwrap();
        assert_eq!(a, json!({ "fill": [3, "sans guillemets"] }));
    }
}
