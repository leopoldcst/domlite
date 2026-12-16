//! Recettes : une tâche `act` réussie, enregistrée sous un nom avec des paramètres `{nom}`,
//! rejouée ensuite sans le modèle (une ou plusieurs fois en un seul appel, ou en ligne de commande).
//!
//! Fichier : `$DOMLITE_FLOWS/<nom>.json`, sinon `~/.local/share/domlite/flows/<nom>.json`.

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Flow {
    pub name: String,
    pub actions: Vec<Value>,
    #[serde(default)]
    pub params: Vec<String>,
    /// Texte attendu dans la réponse (peut contenir des `{param}`) : vérifie chaque rejeu.
    #[serde(default)]
    pub check: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("DOMLITE_FLOWS") {
        return PathBuf::from(d);
    }
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("domlite/flows")
}

fn check_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 64 || !name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
        bail!("nom de recette invalide : lettres, chiffres, - et _ seulement");
    }
    Ok(())
}

/// Paramètres `{nom}` présents dans les actions.
pub fn params_of(actions: &[Value]) -> Vec<String> {
    let s = Value::Array(actions.to_vec()).to_string();
    let mut out: Vec<String> = vec![];
    let mut rest = s.as_str();
    while let Some(a) = rest.find('{') {
        rest = &rest[a + 1..];
        if let Some(b) = rest.find('}') {
            let p = &rest[..b];
            if !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_') && !out.iter().any(|x| x == p) {
                out.push(p.to_string());
            }
        }
    }
    out
}

/// Enregistre une recette. `replace` : {"valeur littérale": "param"} transforme une tâche concrète
/// (ex. « fill "Rechercher" chaussures ») en recette (« fill "Rechercher" {produit} »).
pub fn save(name: &str, mut actions: Vec<Value>, replace: Option<&Value>, check: Option<String>, note: Option<String>) -> Result<Flow> {
    check_name(name)?;
    if actions.is_empty() {
        bail!("aucune action à enregistrer (faire d'abord un act réussi, ou passer actions)");
    }
    let mut check = check;
    if let Some(Value::Object(m)) = replace {
        for (lit, p) in m {
            let p = p.as_str().ok_or_else(|| anyhow!("params : {{\"valeur\": \"nom\"}}"))?;
            let ph = format!("{{{p}}}");
            for a in actions.iter_mut() {
                if let Value::String(s) = a {
                    *s = s.replace(lit.as_str(), &ph);
                }
            }
            check = check.map(|c| c.replace(lit.as_str(), &ph));
        }
    }
    let f = Flow { name: name.into(), params: params_of(&actions), actions, check, note };
    let d = dir();
    std::fs::create_dir_all(&d).with_context(|| format!("création de {}", d.display()))?;
    std::fs::write(d.join(format!("{name}.json")), serde_json::to_string_pretty(&f)?)?;
    Ok(f)
}

pub fn load(name: &str) -> Result<Flow> {
    check_name(name)?;
    let p = dir().join(format!("{name}.json"));
    let s = std::fs::read_to_string(&p).map_err(|_| anyhow!("recette inconnue : {name} (voir flows)"))?;
    Ok(serde_json::from_str(&s)?)
}

pub fn list() -> String {
    let Ok(rd) = std::fs::read_dir(dir()) else { return "(aucune recette)".into() };
    let mut out: Vec<String> = rd
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .filter_map(|s| serde_json::from_str::<Flow>(&s).ok())
        .map(|f| {
            let ps = f.params.iter().map(|p| format!("{p}=…")).collect::<Vec<_>>().join(" ");
            format!("{} {ps} · {} actions{}", f.name, f.actions.len(), f.note.map(|n| format!(" — {n}")).unwrap_or_default())
        })
        .collect();
    out.sort();
    if out.is_empty() {
        "(aucune recette)".into()
    } else {
        out.join("\n")
    }
}

/// Remplace les `{param}` par les valeurs données (échappées pour JSON).
pub fn bind(f: &Flow, args: &Value) -> Result<(Vec<Value>, Option<String>)> {
    let mut s = Value::Array(f.actions.clone()).to_string();
    let mut check = f.check.clone();
    for p in &f.params {
        let v = match args.get(p) {
            Some(Value::String(x)) => x.clone(),
            Some(Value::Null) | None => bail!("paramètre manquant : {p} (recette {} : {})", f.name, f.params.join(", ")),
            Some(x) => x.to_string(),
        };
        let esc = json!(v).to_string();
        s = s.replace(&format!("{{{p}}}"), &esc[1..esc.len() - 1]);
        check = check.map(|c| c.replace(&format!("{{{p}}}"), &v));
    }
    let Value::Array(a) = serde_json::from_str(&s)? else { unreachable!() };
    Ok((a, check))
}

/// Ensembles de paramètres : un objet, ou une liste d'objets (rejeu en série).
pub fn arg_sets(args: &Value) -> Vec<Value> {
    match args.get("args") {
        Some(Value::Array(a)) if !a.is_empty() => a.clone(),
        Some(o @ Value::Object(_)) => vec![o.clone()],
        _ => vec![json!({})],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recette_parametree() {
        let d = std::env::temp_dir().join(format!("domlite-flows-test-{}", std::process::id()));
        std::env::set_var("DOMLITE_FLOWS", &d);
        let acts = vec![json!("goto shop.test"), json!("fill \"Rechercher\" chaussures"), json!("press Enter")];
        let f = save("cherche", acts, Some(&json!({"chaussures": "produit"})), Some("chaussures n°1".into()), None).unwrap();
        assert_eq!(f.params, vec!["produit"]);
        let f = load("cherche").unwrap();
        let (a, c) = bind(&f, &json!({"produit": "pull \"rouge\""})).unwrap();
        assert_eq!(a[1], json!("fill \"Rechercher\" pull \"rouge\""));
        assert_eq!(c.as_deref(), Some("pull \"rouge\" n°1"));
        assert!(bind(&f, &json!({})).is_err());
        assert!(list().contains("cherche produit=…"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
