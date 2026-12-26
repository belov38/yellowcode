use super::wire::esc;
use std::collections::BTreeMap;
use yellowcode_core::service::thin::roxmltree;

#[derive(Default, Debug)]
pub(super) struct ChoiceHistory {
    groups: Vec<Group>,
}

#[derive(Debug)]
struct Group {
    params: String,
    usage: String,
    ty: String,
    items: Vec<Item>,
}

#[derive(Debug)]
struct Item {
    value: String,
    presentation: Option<String>,
    last_hit: String,
    samples: BTreeMap<String, f64>,
    deleted: bool,
    score: f64,
}

struct Delta {
    params: String,
    usage: String,
    ty: String,
    value: String,
    presentation: Option<Option<String>>,
    last_hit: Option<String>,
    samples: Vec<(String, f64)>,
    deleted: Option<bool>,
}

const DEFAULT_USAGE: &str = "FoldersAndItems";
const USAGES: &[&str] = &["Items", "Folders", "FoldersAndItems", "FoldersOrItems"];

#[derive(Debug)]
pub(super) struct BadHistory(pub String);

fn xsi_type(n: roxmltree::Node<'_, '_>) -> Option<String> {
    n.attributes()
        .find(|a| {
            a.name() == "type" && a.namespace() == Some("http://www.w3.org/2001/XMLSchema-instance")
        })
        .map(|a| a.value().to_owned())
}

fn deltas(body: &[u8]) -> Result<Vec<Delta>, BadHistory> {
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let doc = yellowcode_core::service::thin::xml_tree::parse(text)
        .map_err(|e| BadHistory(e.to_string()))?;
    let mut out = Vec::new();
    for group in doc.root_element().children().filter(|n| n.is_element()) {
        if group.tag_name().name() != "group" {
            return Err(BadHistory(format!(
                "unexpected element {}",
                group.tag_name().name()
            )));
        }
        let mut params = String::new();
        let mut usage = DEFAULT_USAGE.to_owned();
        let mut items = Vec::new();
        for part in group.children().filter(|n| n.is_element()) {
            match part.tag_name().name() {
                "choiceParams" => params = text.get(part.range()).unwrap_or_default().to_owned(),
                "usage" => {
                    let u = part.text().unwrap_or_default().trim();
                    if !USAGES.contains(&u) {
                        return Err(BadHistory(format!("usage {u}")));
                    }
                    usage = u.to_owned();
                }
                "items" => items.extend(part.children().filter(|n| n.is_element())),
                other => return Err(BadHistory(format!("unexpected element {other}"))),
            }
        }
        for item in items {
            if item.tag_name().name() != "item" {
                return Err(BadHistory(format!(
                    "unexpected element {}",
                    item.tag_name().name()
                )));
            }
            let mut d: Option<Delta> = None;
            for p in item.children().filter(|n| n.is_element()) {
                let name = p.tag_name().name();
                if name == "value" {
                    d = Some(Delta {
                        params: params.clone(),
                        usage: usage.clone(),
                        ty: xsi_type(p).unwrap_or_default(),
                        value: p.text().unwrap_or_default().to_owned(),
                        presentation: None,
                        last_hit: None,
                        samples: Vec::new(),
                        deleted: None,
                    });
                    continue;
                }
                let Some(d) = d.as_mut() else {
                    return Err(BadHistory(format!("{name} before value")));
                };
                match name {
                    "presentation" => {
                        let nil = p
                            .attributes()
                            .any(|a| a.name() == "nil" && a.value() == "true");
                        d.presentation = Some(if nil {
                            None
                        } else {
                            Some(p.text().unwrap_or_default().to_owned())
                        });
                    }
                    "lastHitDate" => {
                        d.last_hit = Some(p.text().unwrap_or_default().trim().to_owned())
                    }
                    "score" => {}
                    "sample" => {
                        let day = p.attribute("date").map(day_of).unwrap_or_default();
                        let hits = p
                            .attribute("hits")
                            .and_then(|h| h.trim().parse::<f64>().ok())
                            .unwrap_or(0.0);
                        d.samples.push((day, hits));
                    }
                    "deleted" => d.deleted = Some(p.text().unwrap_or_default().trim() == "true"),
                    other => return Err(BadHistory(format!("unexpected element {other}"))),
                }
            }
            match d {
                Some(d) => out.push(d),
                None => return Err(BadHistory(String::from("item without value"))),
            }
        }
    }
    Ok(out)
}

fn day_of(date: &str) -> String {
    date.trim().chars().take(10).collect()
}

pub(super) fn client_day(time: &str) -> Option<String> {
    let t = time.trim();
    if t.len() < 8 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (y, m, d) = (t.get(0..4)?, t.get(4..6)?, t.get(6..8)?);
    let (mn, dn) = (m.parse::<u32>().ok()?, d.parse::<u32>().ok()?);
    if y == "0000" || !(1..=12).contains(&mn) || !(1..=31).contains(&dn) {
        return None;
    }
    Some(format!("{y}-{m}-{d}"))
}

pub(super) fn server_day() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

impl ChoiceHistory {
    pub(super) fn merge(&mut self, body: &[u8]) -> Result<(), BadHistory> {
        for d in deltas(body)? {
            let creating = d.deleted != Some(true);
            let gi = match self
                .groups
                .iter()
                .position(|g| g.params == d.params && g.usage == d.usage && g.ty == d.ty)
            {
                Some(i) => i,
                None if creating => {
                    self.groups.push(Group {
                        params: d.params.clone(),
                        usage: d.usage.clone(),
                        ty: d.ty.clone(),
                        items: Vec::new(),
                    });
                    self.groups.len() - 1
                }
                None => continue,
            };
            let Some(group) = self.groups.get_mut(gi) else {
                continue;
            };
            let ii = match group.items.iter().position(|i| i.value == d.value) {
                Some(i) => i,
                None if creating => {
                    group.items.push(Item {
                        value: d.value.clone(),
                        presentation: None,
                        last_hit: String::new(),
                        samples: BTreeMap::new(),
                        deleted: false,
                        score: 0.0,
                    });
                    group.items.len() - 1
                }
                None => continue,
            };
            let Some(item) = group.items.get_mut(ii) else {
                continue;
            };
            if item.deleted {
                continue;
            }
            if d.deleted == Some(true) {
                item.deleted = true;
                continue;
            }
            if let Some(p) = d.presentation {
                item.presentation = p;
            }
            if let Some(h) = d.last_hit
                && h > item.last_hit
            {
                item.last_hit = h;
            }
            for (day, hits) in d.samples {
                *item.samples.entry(day).or_insert(0.0) += hits;
            }
        }
        Ok(())
    }

    pub(super) fn age(&mut self, today: &str) {
        for g in &mut self.groups {
            let mut total: BTreeMap<&str, f64> = BTreeMap::new();
            let mut old = Vec::new();
            for (i, item) in g.items.iter().enumerate() {
                if item.deleted {
                    continue;
                }
                let mut is_old = false;
                for (day, hits) in &item.samples {
                    if day.as_str() < today {
                        *total.entry(day.as_str()).or_insert(0.0) += hits;
                        is_old = true;
                    }
                }
                if is_old {
                    old.push(i);
                }
            }
            let mut scores = vec![0.0f64; g.items.len()];
            if old.len() > 1 {
                let weight_of = |rank: usize| match rank {
                    0..=6 => 100.0,
                    7..=13 => 75.0,
                    _ => 50.0,
                };
                let sum: f64 = (0..total.len()).map(weight_of).sum();
                let weights: BTreeMap<&str, f64> = total
                    .keys()
                    .rev()
                    .enumerate()
                    .map(|(r, d)| (*d, weight_of(r) / sum))
                    .collect();
                for &i in &old {
                    let Some(item) = g.items.get(i) else { continue };
                    let s: f64 = item
                        .samples
                        .iter()
                        .filter(|(d, _)| d.as_str() < today)
                        .map(|(d, h)| {
                            let t = total.get(d.as_str()).copied().unwrap_or(0.0);
                            let w = weights.get(d.as_str()).copied().unwrap_or(0.0);
                            if t > 0.0 { h / t * w } else { 0.0 }
                        })
                        .sum();
                    if let Some(x) = scores.get_mut(i) {
                        *x = s;
                    }
                }
                let n = old.len() as f64;
                let mean = old.iter().filter_map(|&i| scores.get(i)).sum::<f64>() / n;
                let var = old
                    .iter()
                    .filter_map(|&i| scores.get(i))
                    .map(|s| (s - mean).powi(2))
                    .sum::<f64>()
                    / (n - 1.0);
                let sigma = var.sqrt();
                let band = sigma * (2.0 * (1.0f64 / 0.7).ln()).sqrt();
                for &i in &old {
                    if let Some(s) = scores.get_mut(i) {
                        if sigma > 0.0 && (*s < mean || (*s - mean).abs() < band) {
                            *s = 0.0;
                        }
                    }
                }
            }
            for (item, s) in g.items.iter_mut().zip(scores) {
                item.score = s;
            }
        }
    }

    pub(super) fn write(&self, prefix: &str) -> String {
        let mut out = String::new();
        for g in &self.groups {
            let shown: Vec<&Item> = g.items.iter().filter(|i| !i.deleted).collect();
            if shown.is_empty() {
                continue;
            }
            if prefix.is_empty() {
                out.push_str("<group xmlns=\"http://v8.1c.ru/8.2/managed-application/core\">");
            } else {
                out.push_str(&format!("<{prefix}group>"));
            }
            out.push_str(&g.params);
            if g.usage != DEFAULT_USAGE {
                out.push_str(&format!("<{prefix}usage>{}</{prefix}usage>", esc(&g.usage)));
            }
            out.push_str(&format!("<{prefix}items>"));
            for i in shown {
                out.push_str(&format!("<{prefix}item>"));
                if g.ty.is_empty() {
                    out.push_str(&format!("<{prefix}value>{}</{prefix}value>", esc(&i.value)));
                } else {
                    out.push_str(&format!(
                        "<{prefix}value xsi:type=\"{}\">{}</{prefix}value>",
                        esc(&g.ty),
                        esc(&i.value)
                    ));
                }
                if let Some(p) = &i.presentation {
                    out.push_str(&format!(
                        "<{prefix}presentation>{}</{prefix}presentation>",
                        esc(p)
                    ));
                }
                out.push_str(&format!("<{prefix}score>{}</{prefix}score>", i.score));
                if !i.last_hit.is_empty() {
                    out.push_str(&format!(
                        "<{prefix}lastHitDate>{}</{prefix}lastHitDate>",
                        esc(&i.last_hit)
                    ));
                }
                out.push_str(&format!(
                    "<{prefix}deleted>false</{prefix}deleted></{prefix}item>"
                ));
            }
            out.push_str(&format!("</{prefix}items></{prefix}group>"));
        }
        out
    }
}
