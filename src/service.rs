//! Couche « outils » commune au serveur MCP, à l'API HTTP et au shell.

use crate::browser::Options;
use crate::engine::Engine;
use crate::flows;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use tokio::sync::Mutex;

pub struct Service {
    opts: Options,
    eng: Mutex<Option<Engine>>,
    /// Actions du dernier `act` réussi : `flow_save` peut les enregistrer sans les retaper.
    last: std::sync::Mutex<Vec<Value>>,
}

fn str_arg<'a>(args: &'a Value, k: &str) -> Option<&'a str> {
    args.get(k).and_then(Value::as_str).filter(|s| !s.is_empty())
}

impl Service {
    pub fn new(opts: Options) -> Self {
        Self { opts, eng: Mutex::new(None), last: std::sync::Mutex::new(vec![]) }
    }

    /// Ferme Chromium et efface son profil (arrêt du serveur).
    pub async fn shutdown(&self) {
        if let Ok(mut g) = tokio::time::timeout(std::time::Duration::from_secs(2), self.eng.lock()).await {
            *g = None;
        }
    }

    /// Lance Chromium tout de suite (le premier appel n'attend pas le démarrage).
    pub async fn warm(&self) {
        let mut g = self.eng.lock().await;
        if g.is_none() {
            match Engine::launch(self.opts.clone()).await {
                Ok(e) => *g = Some(e),
                Err(e) => eprintln!("domlite : préchauffage impossible : {e:#}"),
            }
        }
    }

    /// Appelle un outil. Chromium est lancé au premier appel et relancé s'il meurt.
    pub async fn call(&self, tool: &str, args: Value) -> Result<String> {
        // Recettes : sans navigateur pour enregistrer et lister.
        match tool {
            "flows" => return Ok(flows::list()),
            "flow_save" => {
                let name = str_arg(&args, "name").ok_or_else(|| anyhow!("flow_save : paramètre name manquant"))?;
                let actions = match args.get("actions") {
                    Some(Value::Array(a)) => a.clone(),
                    Some(Value::String(s)) => s.split(['\n', ';']).filter(|l| !l.trim().is_empty()).map(|l| json!(l)).collect(),
                    _ => self.last.lock().unwrap().clone(),
                };
                let f = flows::save(name, actions, args.get("params"), str_arg(&args, "check").map(String::from), str_arg(&args, "note").map(String::from))?;
                let ps = if f.params.is_empty() { "aucun paramètre".to_string() } else { f.params.join(", ") };
                return Ok(format!(
                    "✓ recette « {} » enregistrée · {} actions · paramètres : {ps}\n{}",
                    f.name,
                    f.actions.len(),
                    f.actions.iter().map(|a| format!("  {}", a.as_str().map(String::from).unwrap_or_else(|| a.to_string()))).collect::<Vec<_>>().join("\n")
                ));
            }
            _ => {}
        }
        let mut g = self.eng.lock().await;
        if g.as_ref().map(Engine::is_dead).unwrap_or(true) {
            *g = Some(Engine::launch(self.opts.clone()).await?);
        }
        let e = g.as_mut().unwrap();
        let r = match tool {
            "goto" => {
                let url = str_arg(&args, "url").ok_or_else(|| anyhow!("goto : paramètre url manquant"))?;
                e.goto(url).await
            }
            // act avec `tasks` : plusieurs listes d'actions indépendantes, exécutées en parallèle.
            "act" if matches!(args.get("tasks"), Some(Value::Array(t)) if !t.is_empty()) => {
                let tasks: Vec<Vec<Value>> = args["tasks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|t| match t {
                        Value::Array(a) => a.clone(),
                        Value::String(s) => s.split(['\n', ';']).filter(|l| !l.trim().is_empty()).map(|l| json!(l)).collect(),
                        _ => vec![],
                    })
                    .collect();
                let quiet = args.get("settle").and_then(Value::as_u64).unwrap_or(20);
                e.act_tasks(tasks, quiet).await
            }
            // act avec `args` (liste de jeux de valeurs) : les actions sont un modèle à {param},
            // rejoué pour chaque jeu dans le même appel.
            "act" if matches!(args.get("args"), Some(Value::Array(a)) if !a.is_empty()) => {
                let actions = match args.get("actions") {
                    Some(Value::Array(a)) => a.clone(),
                    Some(Value::String(s)) => s.split(['\n', ';']).filter(|l| !l.trim().is_empty()).map(|l| json!(l)).collect(),
                    _ => return Err(anyhow!("act : paramètre actions manquant")),
                };
                let f = flows::Flow { name: "act".into(), params: flows::params_of(&actions), actions, check: str_arg(&args, "check").map(String::from), note: None };
                if f.params.is_empty() {
                    return Err(anyhow!("act avec args : mettre des {{param}} dans les actions"));
                }
                run_sets(e, &f, &flows::arg_sets(&args)).await
            }
            "act" => {
                let actions = match args.get("actions") {
                    Some(Value::Array(a)) => a.clone(),
                    Some(Value::String(s)) => s.split(['\n', ';']).filter(|l| !l.trim().is_empty()).map(|l| json!(l)).collect(),
                    _ => return Err(anyhow!("act : paramètre actions manquant")),
                };
                let quiet = args.get("settle").and_then(Value::as_u64).unwrap_or(20);
                let r = e.act(actions.clone(), quiet).await;
                if matches!(&r, Ok(o) if o.starts_with('✓')) {
                    *self.last.lock().unwrap() = actions;
                }
                r
            }
            "flow_run" => {
                let name = str_arg(&args, "name").ok_or_else(|| anyhow!("flow_run : paramètre name manquant"))?;
                let f = flows::load(name)?;
                run_sets(e, &f, &flows::arg_sets(&args)).await
            }
            "observe" => e.observe().await,
            "index" => {
                let limit = args.get("limit").and_then(Value::as_u64).map(|l| l as usize);
                let refresh = args.get("refresh").and_then(Value::as_bool).unwrap_or(false);
                e.index(str_arg(&args, "filter"), limit, refresh).await
            }
            "text" => e.text(&args).await,
            "net" => e.net(&args).await,
            "read" => {
                let urls: Vec<String> = match args.get("urls") {
                    Some(Value::Array(a)) => a.iter().filter_map(|u| u.as_str().map(String::from)).collect(),
                    Some(Value::String(u)) => vec![u.clone()],
                    _ => return Err(anyhow!("read : paramètre urls manquant")),
                };
                if urls.is_empty() || urls.len() > 16 {
                    return Err(anyhow!("read : de 1 à 16 URL"));
                }
                e.read_many(&urls, args.get("max").and_then(Value::as_u64).unwrap_or(2000)).await
            }
            _ => Err(anyhow!("outil inconnu : {tool}")),
        };
        if r.is_err() && e.is_dead() {
            *g = None;
        }
        r
    }
}

/// Rejoue une recette pour chaque jeu de valeurs, dans le même onglet, et résume chaque rejeu.
async fn run_sets(e: &mut Engine, f: &flows::Flow, sets: &[Value]) -> Result<String> {
    let t0 = std::time::Instant::now();
    let mut out = String::new();
    let (mut ok, n) = (0, sets.len());
    for set in sets {
        let (acts, check) = flows::bind(f, set)?;
        let t = std::time::Instant::now();
        let r = e.act(acts, 20).await?;
        let good = r.starts_with('✓') && check.as_ref().is_none_or(|c| r.contains(c.as_str()));
        ok += good as usize;
        let label = f.params.iter().map(|p| format!("{p}={}", set.get(p).and_then(Value::as_str).unwrap_or("?"))).collect::<Vec<_>>().join(" ");
        let ck = match &check {
            Some(c) if !r.contains(c.as_str()) => format!(" · ✗ « {c} » absent"),
            Some(_) => " · vérifié".into(),
            None => String::new(),
        };
        out.push_str(&format!("\n▶ {} {label} · {} ms{ck}\n{r}", if good { "✓" } else { "✗" }, t.elapsed().as_millis()));
    }
    Ok(format!("recette « {} » · {ok}/{n} réussies · {} ms{out}", f.name, t0.elapsed().as_millis()))
}

pub const INSTRUCTIONS: &str = "Navigateur rapide pour agent. Le plus rapide : faire toute la tâche en UN appel `act` \
en visant les éléments par leur libellé, ex. [\"goto site.fr\", \"fill \\\"Rechercher\\\" chaussures\", \"press Enter\", \"text\"]. \
L'index renvoyé liste les éléments interactifs `[id] rôle \"libellé\"` groupés par zone ; ensuite `act` ne renvoie que \
les changements (+ ajouté, - retiré, ~ modifié). Les attentes (navigation, réseau, rendu) sont automatiques : pas de `wait`. \
`read` lit plusieurs pages en parallèle, `net` donne les données JSON reçues par la page. Images, vidéos, polices et pubs sont bloquées. \
Tâche répétitive (même démarche pour plusieurs valeurs) : la réussir une fois avec act, `flow_save` avec des paramètres, \
puis `flow_run` avec la liste des valeurs : toutes les répétitions en un appel, sans repasser par le modèle. \
Plusieurs tâches indépendantes : un seul `act` avec `tasks` (en parallèle). Élément qui n'apparaît pas toujours : `click? \"…\"`.";

pub fn tools() -> Value {
    json!([
        {
            "name": "flow_save",
            "description": "Enregistre une tâche réussie comme recette rejouable SANS le modèle. Sans `actions`, prend celles du dernier act réussi. \
`params` transforme des valeurs en paramètres : {\"chaussures\": \"produit\"} → {produit}. `check` : texte attendu à chaque rejeu.",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string" }, "actions": { "type": "array", "items": { "type": "string" } },
                "params": { "type": "object", "additionalProperties": { "type": "string" } },
                "check": { "type": "string" }, "note": { "type": "string" } }, "required": ["name"] }
        },
        {
            "name": "flow_run",
            "description": "Rejoue une recette. `args` = {param: valeur} ou une LISTE de jeux de valeurs : toutes les répétitions en un seul appel \
(ex. chercher 10 produits). Chaque rejeu est vérifié (check) ; la réponse donne le résultat de chacun.",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string" }, "args": { "type": ["object", "array"] } }, "required": ["name"] }
        },
        {
            "name": "flows",
            "description": "Liste les recettes enregistrées et leurs paramètres.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "goto",
            "description": "Ouvre une URL et renvoie l'index compact des éléments interactifs ([id] rôle : libellé).",
            "inputSchema": { "type": "object", "properties": { "url": { "type": "string" } }, "required": ["url"] }
        },
        {
            "name": "act",
            "description": "Exécute une liste d'actions en UN appel (même à travers plusieurs pages), attend tout seul que la page soit prête et renvoie seulement les changements. \
Tâche répétée sur plusieurs valeurs : mettre des {param} dans les actions et passer args = [{param: valeur}, …] (et check = texte attendu) : \
toutes les répétitions en un seul appel. \
Cible = id `3` ou libellé entre guillemets `\"Ajouter au panier\"` (`#2` = 2e correspondance) ; un libellé attend que l'élément apparaisse, donc il survit aux navigations. \
Actions : 'goto URL' · 'click CIBLE' · 'fill CIBLE texte' · 'type CIBLE texte' (frappe native, autocomplétions) · 'select CIBLE option' · \
'check CIBLE' / 'uncheck CIBLE' · 'press Enter' / 'press CIBLE Enter' · 'submit CIBLE' · 'hover CIBLE' · 'scroll down|up|top|bottom|CIBLE' · \
'text [max]' (lit le contenu principal) · 'items [mot]' (seulement les items de liste : produits, résultats, lignes) · \
'pages \"Suivant\" N' (suit la pagination ou 'pages scroll N' le défilement infini, et renvoie tous les items vus) · \
'wait texte attendu' · 'back' · 'forward' · 'eval expression JS' · 'mouse CIBLE' (vrai clic souris, rarement utile). \
Les items s'affichent une ligne chacun : '• [12] Titre · [14] button \"Ajouter\" — 45 € En stock'. ↕ signale un réordonnancement (tri). \
Suffixe `?` = étape facultative, ignorée si la cible manque : 'click? \"Tout refuser\"' (bandeau, fenêtre surgissante). \
S'arrête à la première erreur ; un libellé introuvable renvoie les libellés proches avec leur id. \
Tâches INDÉPENDANTES (sites ou recherches différents) : `tasks` = [[actions…], [actions…]] les exécute en parallèle, un onglet chacune, en UN appel.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "actions": { "type": "array", "items": { "type": ["string", "object"] }, "description": "ex. [\"fill 1 chaussures\", \"click 2\"]" },
                    "settle": { "type": "integer", "description": "ms de calme du DOM exigées après les actions (défaut 20)" },
                    "args": { "type": "array", "items": { "type": "object" }, "description": "jeux de valeurs pour les {param} des actions : une répétition par jeu" },
                    "check": { "type": "string", "description": "texte attendu dans chaque répétition (peut contenir des {param})" },
                    "tasks": { "type": "array", "items": { "type": "array", "items": { "type": "string" } },
                        "description": "2 à 8 tâches INDÉPENDANTES (listes d'actions) exécutées en parallèle, chacune dans son onglet (à la place de actions) ; chaque tâche après la 1re commence par goto. N tâches ≈ le temps de la plus lente, en un seul appel." }
                },
                "required": []
            }
        },
        {
            "name": "observe",
            "description": "Renvoie les changements de la page depuis le dernier appel (utile si la page évolue seule).",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "index",
            "description": "Index complet depuis le cache du moteur, sans toucher la page (refresh=true pour rescanner). filter : mots à chercher (sans accents ni casse).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "filter": { "type": "string" },
                    "limit": { "type": "integer" },
                    "refresh": { "type": "boolean" }
                }
            }
        },
        {
            "name": "net",
            "description": "Réponses JSON reçues par la page (fetch/XHR) : souvent les données propres derrière l'affichage (résultats, prix, listes). Aperçu compact par défaut ; full=true pour tout.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "filter": { "type": "string", "description": "morceau d'URL" },
                    "last": { "type": "integer", "description": "nombre de réponses (défaut 5)" },
                    "max": { "type": "integer", "description": "caractères par réponse (défaut 3000)" },
                    "full": { "type": "boolean" }
                }
            }
        },
        {
            "name": "read",
            "description": "Lit le texte principal de plusieurs pages EN PARALLÈLE (un onglet chacune, l'onglet courant n'est pas touché). Idéal pour comparer ou rechercher : 5 pages ≈ le temps d'une seule.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "urls": { "type": "array", "items": { "type": "string" }, "description": "1 à 16 URL" },
                    "max": { "type": "integer", "description": "caractères par page (défaut 2000)" }
                },
                "required": ["urls"]
            }
        },
        {
            "name": "text",
            "description": "Lit le texte visible : contenu principal par défaut, ou un élément (id), ou un sélecteur CSS. Tronqué à max caractères (défaut 3000) à partir de from.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "integer" },
                    "selector": { "type": "string" },
                    "max": { "type": "integer" },
                    "from": { "type": "integer" }
                }
            }
        }
    ])
}
