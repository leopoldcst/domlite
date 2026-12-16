mod browser;
mod cdp;
mod engine;
mod flows;
mod http;
mod mcp;
mod render;
mod service;

use anyhow::Result;
use clap::{Args, Parser, Subcommand};
use serde_json::json;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tokio::io::{AsyncBufReadExt, BufReader};

#[derive(Parser)]
#[command(name = "domlite", version, about = "Moteur de navigation rapide pour agents IA")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
    #[command(flatten)]
    opts: OptArgs,
}

#[derive(Args)]
struct OptArgs {
    /// Chemin du binaire Chromium / Chrome
    #[arg(long, global = true)]
    chrome: Option<PathBuf>,
    /// Affiche la fenêtre du navigateur
    #[arg(long, global = true)]
    headful: bool,
    /// Ne bloque ni images, ni médias, ni pubs
    #[arg(long, global = true)]
    no_block: bool,
    /// Bloque aussi les CSS (plus rapide, visibilité approximative)
    #[arg(long, global = true)]
    block_css: bool,
    /// Lance Chromium sans bac à sable
    #[arg(long, global = true)]
    no_sandbox: bool,
}

#[derive(Subcommand)]
enum Cmd {
    /// API HTTP JSON sur 127.0.0.1
    Serve {
        #[arg(long, default_value_t = 7777)]
        port: u16,
    },
    /// Serveur MCP sur stdio (pour Claude Code, etc.)
    Mcp,
    /// Shell interactif : goto URL, observe, index [mots], text [id], ou actions séparées par « ; »
    Shell,
    /// Compare chargement filtré / non filtré et taille HTML / index
    Bench { url: String },
    /// Rejoue une recette sans modèle : domlite run NOM param=valeur … (plusieurs jeux séparés par « -- »)
    Run {
        name: String,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Liste les recettes enregistrées
    Flows,
    /// Extrait une archive zip (utilisé par install.sh pour Chromium, sans dépendre d'unzip)
    #[command(hide = true)]
    Unzip { archive: std::path::PathBuf, dest: std::path::PathBuf },
}

impl OptArgs {
    fn options(&self) -> browser::Options {
        browser::Options {
            chrome: self.chrome.clone(),
            headful: self.headful,
            block: !self.no_block,
            block_css: self.block_css,
            no_sandbox: self.no_sandbox,
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let opts = cli.opts.options();
    match cli.cmd {
        Cmd::Serve { port } => {
            let svc = Arc::new(service::Service::new(opts));
            let w = svc.clone();
            tokio::spawn(async move { w.warm().await });
            let r = tokio::select! {
                r = http::serve(svc.clone(), port) => r,
                _ = stop_signal() => Ok(()),
            };
            svc.shutdown().await;
            r
        }
        Cmd::Mcp => {
            let svc = Arc::new(service::Service::new(opts));
            let w = svc.clone();
            tokio::spawn(async move { w.warm().await });
            let r = tokio::select! {
                r = mcp::run(svc.clone()) => r,
                _ = stop_signal() => Ok(()),
            };
            svc.shutdown().await;
            r
        }
        Cmd::Shell => shell(service::Service::new(opts)).await,
        Cmd::Bench { url } => bench(&url, opts).await,
        Cmd::Flows => {
            println!("{}", flows::list());
            Ok(())
        }
        Cmd::Unzip { archive, dest } => {
            // `extract` garde les droits Unix (exécutables de Chromium compris).
            let file = std::fs::File::open(&archive)?;
            zip::ZipArchive::new(file)?.extract(&dest)?;
            Ok(())
        }
        Cmd::Run { name, args } => {
            // param=valeur … ; « -- » sépare plusieurs jeux de valeurs (rejoués en série, un seul Chromium).
            let mut sets = vec![serde_json::Map::new()];
            for a in args {
                if a == "--" {
                    sets.push(serde_json::Map::new());
                } else if let Some((k, v)) = a.split_once('=') {
                    sets.last_mut().unwrap().insert(k.to_string(), json!(v));
                } else {
                    anyhow::bail!("argument attendu : param=valeur (reçu « {a} »)");
                }
            }
            let sets: Vec<serde_json::Value> = sets.into_iter().filter(|m| !m.is_empty()).map(serde_json::Value::Object).collect();
            let svc = service::Service::new(opts);
            let r = svc.call("flow_run", json!({ "name": name, "args": sets })).await;
            svc.shutdown().await;
            let out = r?;
            println!("{out}");
            // Code de sortie 1 si un rejeu a échoué (« k/n réussies » avec k < n).
            let all_ok = out.lines().next().and_then(|l| l.split(" · ").find(|p| p.ends_with("réussies"))).is_some_and(|p| {
                let (k, n) = p.trim_end_matches(" réussies").split_once('/').unwrap_or(("0", "1"));
                k == n
            });
            if all_ok {
                Ok(())
            } else {
                std::process::exit(1)
            }
        }
    }
}

/// SIGTERM (kill), SIGINT (Ctrl+C) ou SIGHUP : arrêt propre, Chromium compris.
async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let (Ok(mut t), Ok(mut i), Ok(mut h)) = (signal(SignalKind::terminate()), signal(SignalKind::interrupt()), signal(SignalKind::hangup())) else {
            return std::future::pending().await;
        };
        tokio::select! { _ = t.recv() => {}, _ = i.recv() => {}, _ = h.recv() => {} }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

async fn shell(svc: service::Service) -> Result<()> {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    loop {
        eprint!("domlite> ");
        let _ = std::io::stderr().flush();
        let Some(line) = lines.next_line().await? else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (cmd, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        let r = match cmd {
            "q" | "quit" | "exit" => break,
            "goto" | "open" => svc.call("goto", json!({ "url": rest })).await,
            "observe" | "o" => svc.call("observe", json!({})).await,
            "index" | "i" => svc.call("index", json!({ "filter": rest })).await,
            "text" | "t" => {
                let args = match rest.parse::<u64>() {
                    Ok(id) => json!({ "id": id }),
                    Err(_) if !rest.is_empty() => json!({ "selector": rest }),
                    Err(_) => json!({}),
                };
                svc.call("text", args).await
            }
            _ => {
                let actions: Vec<_> = line.split(';').map(str::trim).filter(|s| !s.is_empty()).map(|s| json!(s)).collect();
                svc.call("act", json!({ "actions": actions })).await
            }
        };
        match r {
            Ok(t) => println!("{t}\n"),
            Err(e) => println!("Erreur : {e:#}\n"),
        }
    }
    Ok(())
}

async fn bench(url: &str, opts: browser::Options) -> Result<()> {
    let mut last_view = String::new();
    for block in [false, true] {
        let mut o = opts.clone();
        o.block = block;
        let t = Instant::now();
        let mut e = engine::Engine::launch(o).await?;
        let launch = t.elapsed().as_millis();
        let t = Instant::now();
        let view = e.goto(url).await?;
        let load = t.elapsed().as_millis();
        let html = e.eval_value("document.documentElement.outerHTML.length").await?.as_u64().unwrap_or(0);
        let t = Instant::now();
        e.observe().await?;
        let obs = t.elapsed().as_micros();
        let t = Instant::now();
        e.index(None, None, false).await?;
        let idx = t.elapsed().as_micros();
        let index_len = view.chars().count() as u64;
        println!(
            "{:<14} lancement {launch:>5} ms · goto+index {load:>5} ms · HTML {:>8} car. (~{} tokens) · index {:>6} car. (~{} tokens, ×{} plus petit) · observe sans changement {obs} µs · index depuis cache {idx} µs",
            if block { "avec filtrage" } else { "sans filtrage" },
            html, html / 4, index_len, index_len / 4, html / index_len.max(1)
        );
        last_view = view;
    }
    println!("\n{}", last_view.lines().take(40).collect::<Vec<_>>().join("\n"));
    Ok(())
}
