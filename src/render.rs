//! Cache des éléments côté Rust et rendu texte compact pour l'IA.
//!
//! Format :
//! ```text
//! # Titre
//! url · 42 éléments · défilement 0%
//! ## form recherche
//! [3] input "Rechercher un produit" = "chaussures" *requis
//! [5] select "Catégorie" = "Livres" {Toutes|Livres|Jeux}
//! ## nav Sommaire
//! [9] Début · [10] Histoire · [12] Caractéristiques
//! ```

use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write;

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Node {
    pub i: u32,
    pub r: String,
    #[serde(default)]
    pub l: String,
    pub t: Option<String>,
    pub v: Option<String>,
    pub c: Option<u8>,
    pub x: Option<u8>,
    pub s: Option<u8>,
    pub d: Option<u8>,
    pub o: Option<Vec<String>>,
    pub on: Option<u32>,
    /// Contexte (libellés en double).
    pub k: Option<String>,
    /// Requis, lecture seule, page actuelle.
    pub q: Option<u8>,
    pub ro: Option<u8>,
    pub cu: Option<u8>,
    /// Message d'erreur du champ.
    pub e: Option<String>,
    /// Domaine externe d'un lien.
    pub h: Option<String>,
    /// Zone : header, nav …, form …, dialog …
    pub g: Option<String>,
    /// Item de liste (carte, résultat, ligne) et son texte.
    pub it: Option<u32>,
    pub ix: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct PageInfo {
    #[serde(default)]
    pub scroll: i32,
    pub focus: Option<u32>,
    pub modal: Option<String>,
    pub status: Option<u16>,
}

#[derive(Deserialize, Debug)]
pub struct Diff {
    pub doc: String,
    pub full: bool,
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub add: Vec<Node>,
    #[serde(default)]
    pub rem: Vec<u32>,
    #[serde(default)]
    pub chg: Vec<Node>,
    /// Ordre des éléments dans la page, quand il a changé.
    pub ord: Option<Vec<u32>>,
    pub n: usize,
    #[serde(default)]
    pub vp: Vec<u32>,
    #[serde(default)]
    pub page: PageInfo,
    #[serde(default)]
    pub msgs: Vec<String>,
    #[serde(default)]
    pub dialogs: Vec<String>,
    /// Durée du scan dans la page (ms), en mode trace seulement.
    /// Texte de chaque item (une fois par item ; recopié sur ses éléments par `expand`).
    #[serde(default)]
    pub ixs: std::collections::HashMap<u32, String>,
    #[serde(default)]
    pub js: f64,
    #[serde(default)]
    pub lay: f64,
    #[serde(default)]
    pub tin: f64,
    #[serde(default)]
    pub tout: f64,
}

#[derive(Default)]
pub struct Cache {
    pub doc: String,
    pub url: String,
    pub title: String,
    pub nodes: BTreeMap<u32, Node>,
    /// Ordre des éléments dans la page.
    pub order: Vec<u32>,
    pub vp: HashSet<u32>,
    pub page: PageInfo,
}

fn role_of(n: &Node) -> String {
    match &n.t {
        Some(t) => format!("{}:{}", n.r, t),
        None => n.r.clone(),
    }
}

/// Une ligne : `[id] rôle "libellé" états`.
pub fn line(n: &Node) -> String {
    let mut s = format!("[{}] {}", n.i, role_of(n));
    if let Some(c) = n.c {
        s.push_str(if c == 1 { " [x]" } else { " [ ]" });
    }
    if n.l.is_empty() {
        s.push_str(" (sans nom)");
    } else {
        let _ = write!(s, " \"{}\"", n.l);
    }
    extras(n, &mut s);
    s
}

fn extras(n: &Node, s: &mut String) {
    if let Some(k) = n.k.as_ref().or(n.ix.as_ref()) {
        let _ = write!(s, " ‹{k}›");
    }
    if let Some(v) = &n.v {
        let _ = write!(s, " = \"{v}\"");
    }
    if let Some(o) = &n.o {
        let more = n.on.map(|t| format!("|…+{}", t as usize - o.len())).unwrap_or_default();
        let _ = write!(s, " {{{}{}}}", o.join("|"), more);
    }
    match n.x {
        Some(1) => s.push_str(" (ouvert)"),
        Some(_) => s.push_str(" (fermé)"),
        None => {}
    }
    if n.s == Some(1) {
        s.push_str(" (sélectionné)");
    }
    if n.cu == Some(1) {
        s.push_str(" (actuel)");
    }
    if n.q == Some(1) {
        s.push_str(" *requis");
    }
    if n.ro == Some(1) {
        s.push_str(" (lecture seule)");
    }
    if n.d == Some(1) {
        s.push_str(" (désactivé)");
    }
    if let Some(h) = &n.h {
        let _ = write!(s, " ↗{h}");
    }
    if let Some(e) = &n.e {
        let _ = write!(s, " ⚠ \"{e}\"");
    }
}

/// Liens de pagination : toujours gardés dans l'index, même tronqué.
fn is_pager(n: &Node) -> bool {
    let l = fold(&n.l);
    let l = l.trim_matches(|c: char| !c.is_alphanumeric() && c != '›' && c != '»');
    matches!(
        l,
        "next" | "next page" | "suivant" | "suivante" | "page suivante" | "previous" | "prev" | "precedent" | "precedente"
            | "page precedente" | "more" | "plus" | "load more" | "show more" | "voir plus" | "afficher plus" | "charger plus"
            | "›" | "»" | "older" | "newer" | "older posts" | "newer posts"
    )
}

/// Un lien « simple » peut être rendu en liste compacte : `[9] Début · [10] Histoire`.
fn inline_link(n: &Node) -> bool {
    n.r == "link" && !n.l.is_empty() && n.v.is_none() && n.e.is_none() && n.d.is_none() && n.x.is_none()
}

fn inline_item(n: &Node) -> String {
    let mut s = format!("[{}] {}", n.i, n.l);
    if n.cu == Some(1) {
        s.push_str(" (actuel)");
    }
    if let Some(h) = &n.h {
        let _ = write!(s, " ↗{h}");
    }
    s
}

/// Un item de liste sur une ligne : `• [55] Titre · [57] button "Ajouter" — 45 € En stock`.
fn item_line(ns: &[&Node]) -> String {
    let mut s = String::from("• ");
    for (k, n) in ns.iter().enumerate() {
        if k > 0 {
            s.push_str(" · ");
        }
        if inline_link(n) {
            s.push_str(&inline_item(n));
        } else {
            let mut m = Node { k: None, ix: None, ..(*n).clone() };
            m.it = None;
            s.push_str(&line(&m));
        }
    }
    if let Some(ix) = ns.iter().find_map(|n| n.ix.as_ref()) {
        let _ = write!(s, " — {ix}");
    }
    s
}

/// Regroupe les nœuds consécutifs d'un même item.
fn runs<'a>(nodes: &[&'a Node]) -> Vec<Vec<&'a Node>> {
    let mut out: Vec<Vec<&Node>> = vec![];
    for n in nodes {
        match (out.last_mut(), n.it) {
            (Some(last), Some(it)) if last[0].it == Some(it) => last.push(n),
            _ => out.push(vec![n]),
        }
    }
    out
}

/// Rend une suite de nœuds groupés par zone, avec les liens consécutifs en ligne
/// et un item de liste par ligne.
fn render_nodes(nodes: &[&Node], out: &mut String) {
    fn flush(links: &mut Vec<&Node>, out: &mut String) {
        if links.len() < 3 {
            for n in links.drain(..) {
                out.push('\n');
                out.push_str(&line(n));
            }
            return;
        }
        let mut cur = String::from("\nliens : ");
        for (k, n) in links.drain(..).enumerate() {
            if k > 0 {
                if cur.len() > 110 {
                    out.push_str(&cur);
                    cur = String::from("\n  ");
                } else {
                    cur.push_str(" · ");
                }
            }
            cur.push_str(&inline_item(n));
        }
        out.push_str(&cur);
    }
    let mut group: Option<&str> = None;
    let mut links: Vec<&Node> = vec![];
    for run in runs(nodes) {
        let n = run[0];
        let g = n.g.as_deref().unwrap_or("");
        if group != Some(g) {
            flush(&mut links, out);
            if !g.is_empty() || group.is_some() {
                let _ = write!(out, "\n## {}", if g.is_empty() { "page" } else { g });
            }
            group = Some(g);
        }
        if n.it.is_some() {
            flush(&mut links, out);
            out.push('\n');
            out.push_str(&item_line(&run));
        } else if inline_link(n) {
            links.push(n);
        } else {
            flush(&mut links, out);
            out.push('\n');
            out.push_str(&line(n));
        }
    }
    flush(&mut links, out);
}

/// Minuscules, sans accents : pour la recherche dans l'index.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => 'a',
            'ç' => 'c',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' | 'ì' => 'i',
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ÿ' | 'ý' => 'y',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

fn short_url(u: &str) -> &str {
    u.strip_prefix("https://").or_else(|| u.strip_prefix("http://")).unwrap_or(u)
}

impl Cache {
    /// Les items de liste de la page, une ligne chacun, filtrés par mots (sans accents).
    pub fn item_lines(&self, filter: Option<&str>) -> Vec<String> {
        let words: Vec<String> = filter.map(|f| fold(f).split_whitespace().map(String::from).collect()).unwrap_or_default();
        let nodes: Vec<&Node> = self.order.iter().filter_map(|i| self.nodes.get(i)).filter(|n| n.it.is_some()).collect();
        runs(&nodes)
            .into_iter()
            .map(|r| item_line(&r))
            .filter(|l| {
                let f = fold(l);
                words.iter().all(|w| f.contains(w.as_str()))
            })
            .collect()
    }

    fn header(&self, shown: usize) -> String {
        let mut h = format!("# {}\n{}", if self.title.is_empty() { "(sans titre)" } else { &self.title }, short_url(&self.url));
        let total = self.nodes.len();
        if shown < total {
            let _ = write!(h, " · {shown}/{total} éléments");
        } else {
            let _ = write!(h, " · {total} éléments");
        }
        if self.page.scroll >= 0 {
            let _ = write!(h, " · défilement {}%", self.page.scroll);
        }
        if let Some(st) = self.page.status.filter(|s| *s >= 400) {
            let _ = write!(h, " · HTTP {st}");
        }
        if let Some(f) = self.page.focus {
            let _ = write!(h, " · focus [{f}]");
        }
        if let Some(m) = &self.page.modal {
            let _ = write!(h, "\n⚠ modale ouverte « {m} » : agir dans sa zone");
        }
        h
    }

    /// Index depuis le cache (aucun accès à la page).
    /// `budget` (caractères) : au-delà, on garde l'écran visible, les contrôles et les liens
    /// dans l'ordre jusqu'à épuisement ; le reste est compté.
    pub fn render(&self, filter: Option<&str>, budget: usize) -> String {
        let words: Vec<String> = filter.map(|f| fold(f).split_whitespace().map(String::from).collect()).unwrap_or_default();
        let matched: Vec<&Node> = self
            .order
            .iter()
            .filter_map(|i| self.nodes.get(i))
            .filter(|n| {
                words.is_empty() || {
                    let hay = fold(&format!("{} {} {} {} {}", n.r, n.l, n.v.as_deref().unwrap_or(""), n.k.as_deref().unwrap_or(""), n.g.as_deref().unwrap_or("")));
                    words.iter().all(|w| hay.contains(w.as_str()))
                }
            })
            .collect();

        let mut body = String::new();
        render_nodes(&matched, &mut body);
        let mut kept = matched.len();
        if body.len() > budget {
            // Unités : un item entier ou un élément seul. Priorité : contrôles hors items,
            // puis ce qui est à l'écran, puis le reste dans l'ordre, jusqu'au budget.
            let units = runs(&matched);
            let cost = |u: &Vec<&Node>| u.iter().map(|n| n.l.len() + 12).sum::<usize>() + u.iter().find_map(|n| n.ix.as_ref()).map_or(0, |x| x.len());
            let mut keep = vec![false; units.len()];
            let mut size = 0;
            for (k, u) in units.iter().enumerate() {
                if u.len() == 1 && u[0].it.is_none() && (!inline_link(u[0]) || is_pager(u[0])) {
                    keep[k] = true;
                    size += cost(u);
                }
            }
            let on = |u: &Vec<&Node>| u.iter().any(|n| self.vp.contains(&n.i));
            let order: Vec<usize> = (0..units.len()).filter(|&k| on(&units[k])).chain((0..units.len()).filter(|&k| !on(&units[k]))).collect();
            for k in order {
                if size > budget {
                    break;
                }
                if !keep[k] {
                    keep[k] = true;
                    size += cost(&units[k]);
                }
            }
            let sel: Vec<&Node> = units.iter().zip(&keep).filter(|(_, k)| **k).flat_map(|(u, _)| u.iter().copied()).collect();
            kept = sel.len();
            body.clear();
            render_nodes(&sel, &mut body);
            if kept < matched.len() {
                let _ = write!(body, "\n… +{} autres éléments : index filter=\"mot\" pour les trouver", matched.len() - kept);
            }
        }
        if matched.is_empty() {
            body.push_str(if words.is_empty() { "\n(aucun élément interactif visible)" } else { "\n(aucun élément ne correspond)" });
        }
        self.header(kept) + &body
    }

    /// Applique un diff venu de la page et renvoie son rendu (uniquement les changements).
    pub fn apply(&mut self, mut d: Diff, budget: usize) -> String {
        if !d.ixs.is_empty() {
            for n in d.add.iter_mut().chain(d.chg.iter_mut()) {
                if n.ix.is_none() {
                    if let Some(x) = n.it.and_then(|it| d.ixs.get(&it)) {
                        n.ix = Some(x.clone());
                    }
                }
            }
        }
        let page_changed = d.url != self.url || d.title != self.title;
        let modal_changed = d.page.modal != self.page.modal;
        let mut notes = String::new();
        for m in &d.msgs {
            let _ = write!(notes, "\n! {m}");
        }
        for m in &d.dialogs {
            let _ = write!(notes, "\n! {m}");
        }
        self.doc = d.doc;
        self.url = d.url;
        self.title = d.title;
        self.vp = d.vp.into_iter().collect();
        let status = d.page.status.or(if d.full { None } else { self.page.status });
        self.page = PageInfo { status, ..d.page };

        if d.full {
            self.order = d.ord.unwrap_or_else(|| d.add.iter().map(|n| n.i).collect());
            self.nodes = d.add.into_iter().map(|n| (n.i, n)).collect();
            return self.render(None, budget) + &notes;
        }

        let removed: Vec<Node> = d.rem.iter().filter_map(|i| self.nodes.remove(i)).collect();
        let changes = d.add.len() + d.chg.len() + removed.len();

        let mut out = String::new();
        if page_changed {
            let _ = write!(out, "\n# {}\n{}", self.title, short_url(&self.url));
        }
        if modal_changed {
            match &self.page.modal {
                Some(m) => {
                    let _ = write!(out, "\n⚠ modale ouverte « {m} »");
                }
                None => out.push_str("\nmodale fermée"),
            }
        }
        let added: Vec<&Node> = d.add.iter().collect();
        for run in runs(&added) {
            if run[0].it.is_some() {
                let _ = write!(out, "\n+ {}", item_line(&run));
            } else {
                let _ = write!(out, "\n+ {}", line(run[0]));
            }
        }
        for n in &d.chg {
            let _ = write!(out, "\n~ {}", line(n));
        }
        for n in &removed {
            let _ = write!(out, "\n- {}", line(n));
        }
        for n in d.add.into_iter().chain(d.chg) {
            self.nodes.insert(n.i, n);
        }
        // Ordre : éléments déjà présents qui ont changé de place (tri, déplacement).
        let mut moved = 0;
        if let Some(ord) = d.ord {
            let gone: HashSet<u32> = d.rem.iter().copied().collect();
            let before: Vec<u32> = self.order.iter().copied().filter(|i| !gone.contains(i) && ord.contains(i)).collect();
            let old: HashSet<u32> = before.iter().copied().collect();
            let after: Vec<u32> = ord.iter().copied().filter(|i| old.contains(i)).collect();
            if before != after {
                // Fenêtre : du premier au dernier élément déplacé, étendue à toute la suite d'items
                // qui les entoure (une liste triée se lit en entier, ligne non déplacée comprise).
                let pos: Vec<usize> = (0..after.len()).filter(|&k| after[k] != before[k]).collect();
                let is_item = |k: usize| self.nodes.get(&after[k]).is_some_and(|n| n.it.is_some());
                let (mut lo, mut hi) = (pos[0], *pos.last().unwrap());
                while lo > 0 && is_item(lo - 1) && is_item(lo) {
                    lo -= 1;
                }
                while hi + 1 < after.len() && is_item(hi + 1) && is_item(hi) {
                    hi += 1;
                }
                let sel: Vec<&Node> = after[lo..=hi].iter().filter_map(|a| self.nodes.get(a)).collect();
                moved = sel.len();
                let mut body = String::new();
                render_nodes(&sel, &mut body);
                let _ = write!(out, "\n↕ nouvel ordre :{body}");
            }
            self.order = ord;
        } else {
            self.order.retain(|i| self.nodes.contains_key(i));
        }

        // Si presque tout a changé, l'index (compact) est plus lisible que le diff.
        if changes > 25 && changes * 2 > d.n {
            return format!("(page largement modifiée)\n{}{notes}", self.render(None, budget));
        }
        if changes == 0 && moved == 0 && !page_changed && !modal_changed {
            out.push_str("\n(aucun changement)");
        }
        out.push_str(&notes);
        out.trim_start_matches('\n').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn node(i: u32, l: &str, g: Option<&str>, it: Option<u32>, ix: Option<&str>) -> Node {
        Node { i, r: "link".into(), l: l.into(), g: g.map(String::from), it, ix: ix.map(String::from), ..Default::default() }
    }

    #[test]
    fn groupes_et_items() {
        let ns = vec![
            node(1, "Books to Scrape", Some("header"), None, None),
            node(2, "Home", None, None, None),
            node(3, "Books", None, None, None),
            node(4, "Travel", Some("aside"), None, None),
            node(5, "Titre A", None, Some(1), Some("£45 In stock")),
            Node { r: "button".into(), ..node(6, "Add", None, Some(1), Some("£45 In stock")) },
            node(7, "Titre B", None, Some(2), Some("£12")),
        ];
        let refs: Vec<&Node> = ns.iter().collect();
        let mut out = String::new();
        render_nodes(&refs, &mut out);
        println!("{out}");
        assert_eq!(out.matches("## page").count(), 2, "{out}");
        assert!(out.contains("• [5] Titre A · [6] button \"Add\" — £45 In stock"), "{out}");
    }
}
