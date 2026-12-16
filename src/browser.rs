//! Lancement de Chromium avec des réglages orientés vitesse.

use crate::cdp::Cdp;
use anyhow::{anyhow, bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

#[derive(Clone, Debug)]
pub struct Options {
    pub chrome: Option<PathBuf>,
    pub headful: bool,
    /// Bloque images, médias, polices, pubs et traqueurs.
    pub block: bool,
    /// Bloque aussi les feuilles de style (plus rapide, mais la visibilité devient approximative).
    pub block_css: bool,
    pub no_sandbox: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { chrome: None, headful: false, block: true, block_css: false, no_sandbox: false }
    }
}

pub struct Browser {
    pub cdp: Arc<Cdp>,
    child: Child,
    profile: PathBuf,
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
        // Laisse Chromium finir de mourir avant d'effacer son profil (sinon il peut réécrire dedans).
        for _ in 0..40 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let _ = std::fs::remove_dir_all(&self.profile);
    }
}

/// Profils temporaires laissés par des instances de domlite qui ne tournent plus (arrêt brutal).
fn clean_stale_profiles() {
    let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(pid) = name.strip_prefix("domlite-").and_then(|r| r.split('-').next()).and_then(|p| p.parse::<u32>().ok()) else {
            continue;
        };
        if pid != std::process::id() && !Path::new(&format!("/proc/{pid}")).exists() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

fn newest(dir: &Path, prefix: &str, rel: &str) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .map(|e| e.path().join(rel))
        .filter(|p| p.is_file())
        .collect();
    found.sort();
    found.pop()
}

fn which(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH")?
        .to_string_lossy()
        .split(':')
        .map(|d| Path::new(d).join(name))
        .find(|p| p.is_file())
}

/// Cherche un binaire : `--chrome`, `$DOMLITE_CHROME`, `~/.cache/domlite` (install.sh), Playwright,
/// puis le PATH et les applications macOS.
/// En mode headless, `chrome-headless-shell` est préféré (démarrage plus rapide).
pub fn find_chrome(opts: &Options) -> Result<PathBuf> {
    if let Some(p) = &opts.chrome {
        return Ok(p.clone());
    }
    if let Some(p) = std::env::var_os("DOMLITE_CHROME") {
        return Ok(PathBuf::from(p));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let own = home.join(".cache/domlite");
    let pw = home.join(".cache/ms-playwright");
    let mut cands = vec![];
    if !opts.headful {
        for plat in ["linux64", "mac-arm64", "mac-x64"] {
            let shell = format!("chrome-headless-shell-{plat}/chrome-headless-shell");
            cands.push(newest(&own, "chrome-headless-shell-", &shell));
            cands.push(newest(&pw, "chromium_headless_shell-", &shell));
        }
        cands.push(newest(&pw, "chromium_headless_shell-", "chrome-linux/headless_shell"));
    }
    cands.push(newest(&pw, "chromium-", "chrome-linux64/chrome"));
    cands.push(newest(&pw, "chromium-", "chrome-linux/chrome"));
    for n in ["chromium", "chromium-browser", "google-chrome-stable", "google-chrome"] {
        cands.push(which(n));
    }
    for app in [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
    ] {
        cands.push(Some(PathBuf::from(app)).filter(|p| p.is_file()));
    }
    cands.into_iter().flatten().next().ok_or_else(|| {
        anyhow!("Chromium introuvable : relancer install.sh, passer --chrome <chemin> ou définir DOMLITE_CHROME")
    })
}

pub async fn launch(opts: &Options) -> Result<Browser> {
    let bin = find_chrome(opts)?;
    let shell = bin.to_string_lossy().contains("headless");
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.subsec_nanos();
    if cfg!(target_os = "linux") {
        clean_stale_profiles();
    }
    let profile = std::env::temp_dir().join(format!("domlite-{}-{nanos}", std::process::id()));

    let mut args: Vec<String> = vec![
        "--remote-debugging-port=0".into(),
        format!("--user-data-dir={}", profile.display()),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-extensions".into(),
        "--disable-component-extensions-with-background-pages".into(),
        "--disable-background-networking".into(),
        "--disable-background-timer-throttling".into(),
        "--disable-backgrounding-occluded-windows".into(),
        "--disable-renderer-backgrounding".into(),
        "--disable-ipc-flooding-protection".into(),
        "--disable-sync".into(),
        "--disable-default-apps".into(),
        "--disable-component-update".into(),
        "--disable-domain-reliability".into(),
        "--disable-client-side-phishing-detection".into(),
        "--disable-hang-monitor".into(),
        "--disable-popup-blocking".into(),
        "--disable-prompt-on-repost".into(),
        "--disable-dev-shm-usage".into(),
        "--metrics-recording-only".into(),
        "--no-pings".into(),
        "--mute-audio".into(),
        "--hide-scrollbars".into(),
        "--password-store=basic".into(),
        "--use-mock-keychain".into(),
        "--disable-features=Translate,MediaRouter,OptimizationHints,AutofillServerCommunication,InterestFeedContentSuggestions,CalculateNativeWinOcclusion,PaintHolding".into(),
        "--window-size=1280,900".into(),
    ];
    if opts.block {
        // Les images ne sont même pas demandées au réseau.
        args.push("--blink-settings=imagesEnabled=false".into());
        args.push("--autoplay-policy=user-gesture-required".into());
    }
    if !opts.headful {
        args.push(if shell { "--headless".into() } else { "--headless=new".into() });
        args.push("--disable-gpu".into());
    }
    if opts.no_sandbox || std::env::var_os("DOMLITE_NO_SANDBOX").is_some() {
        args.push("--no-sandbox".into());
    }
    // Options supplémentaires (essais, réglages locaux) : `DOMLITE_CHROME_ARGS="--a --b"`.
    if let Some(extra) = std::env::var_os("DOMLITE_CHROME_ARGS") {
        args.extend(extra.to_string_lossy().split_whitespace().map(String::from));
    }
    args.push("about:blank".into());

    let mut cmd = Command::new(&bin);
    cmd.args(&args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true);
    // Si domlite meurt brutalement (SIGKILL, plantage), le noyau tue Chromium avec lui.
    #[cfg(target_os = "linux")]
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    let mut child = cmd
        .spawn()
        .with_context(|| format!("impossible de lancer {}", bin.display()))?;

    let stderr = child.stderr.take().unwrap();
    let mut lines = BufReader::new(stderr).lines();
    let mut tail: Vec<String> = vec![];
    let ws = tokio::time::timeout(Duration::from_secs(20), async {
        while let Some(l) = lines.next_line().await? {
            if l.contains("DevTools listening on") {
                if let Some(p) = l.find("ws://") {
                    return Ok(l[p..].trim().to_string());
                }
            }
            tail.push(l);
            if tail.len() > 15 {
                tail.remove(0);
            }
        }
        bail!("Chromium s'est arrêté au démarrage :\n{}", tail.join("\n"))
    })
    .await
    .map_err(|_| anyhow!("Chromium ne répond pas (20 s)"))??;

    // On continue à vider stderr pour ne jamais bloquer Chromium.
    tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });

    let cdp = Cdp::connect(&ws).await?;
    Ok(Browser { cdp, child, profile })
}
