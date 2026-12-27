use super::*;
use std::collections::HashMap;

fn rows(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn priority(v: &Value) -> (u8, bool) {
    (
        match v["availability"].as_str() {
            Some("available") => 4,
            Some("requires_account") => 3,
            Some("region_locked") => 2,
            Some("temporarily_unavailable") => 1,
            _ => 0,
        },
        v["discovery"] == "direct",
    )
}
#[derive(Default)]
struct Options {
    indexes: HashMap<Value, usize>,
    values: Vec<Value>,
}
impl Options {
    fn add(&mut self, v: &Value) {
        let key = json!([v["player"]["kind"], v["access"], v["episode"]]);
        let index = *self.indexes.entry(key).or_insert(self.values.len());
        let mut attr = json!({"provider":v["provider"],"optionId":v["id"],"discovery":v["discovery"],"playerProvider":v["player"]["provider"],"availability":v["availability"],"sourceUrl":v["sourceUrl"]});
        strip_null(&mut attr);
        if index == self.values.len() {
            self.values.push(v.clone());
            self.values[index]["attributions"] = json!([]);
        }
        let current = &mut self.values[index];
        let mut attrs = current["attributions"].take();
        let list = attrs.as_array_mut().unwrap();
        for a in rows(&v["attributions"]).iter().chain([&attr]) {
            if !list.contains(a) {
                list.push(a.clone())
            }
        }
        if priority(v) > priority(current) {
            *current = v.clone()
        }
        current["attributions"] = attrs;
    }
}

#[derive(Default)]
struct Episodes {
    indexes: HashMap<Value, usize>,
    entries: Vec<(Value, Options)>,
}
impl Episodes {
    fn add(&mut self, e: &Value, options: &[Value]) {
        let key = json!([
            e["seasonNumber"],
            e["episodeNumber"],
            e["absoluteEpisodeNumber"]
        ]);
        let i = *self.indexes.entry(key).or_insert(self.entries.len());
        if i == self.entries.len() {
            self.entries.push((json!({"seasonNumber":e["seasonNumber"],"episodeNumber":e["episodeNumber"],"absoluteEpisodeNumber":e["absoluteEpisodeNumber"]}),Options::default()));
        }
        let (episode, targets) = &mut self.entries[i];
        if episode["title"].is_null() {
            episode["title"] = e["title"].clone()
        }
        for v in options {
            targets.add(v)
        }
    }
}

pub(super) fn merge<'a>(query: &Value, results: impl Iterator<Item = &'a Value>) -> Value {
    let mut item = Value::Null;
    let mut options = Options::default();
    let mut episodes = Episodes::default();
    let mut sources = vec![];
    let mut seen = std::collections::HashSet::new();
    for r in results {
        if item.is_null() {
            item = r["item"].clone()
        }
        for e in rows(&r["episodes"]).iter().chain(
            rows(&r["seasons"])
                .iter()
                .flat_map(|s| rows(&s["episodes"])),
        ) {
            episodes.add(e, rows(&e["options"]));
        }
        for v in rows(&r["options"]) {
            options.add(v);
            if !v["episode"].is_null() {
                episodes.add(&v["episode"], std::slice::from_ref(v))
            }
        }
        for s in rows(&r["sourceProviders"]) {
            let ids = s.get("ids").cloned().unwrap_or_else(|| json!({}));
            if seen.insert(json!([s["provider"], s["url"], ids])) {
                sources.push(s)
            }
        }
    }
    let mut out = json!({"query":query,"item":item,"sourceProviders":sources});
    out["options"] = Value::Array(options.values);
    if !episodes.entries.is_empty() {
        let mut seasons = BTreeMap::<u64, Vec<Value>>::new();
        let mut flat = vec![];
        for (mut e, opts) in episodes.entries {
            e["options"] = Value::Array(opts.values);
            if let Some(n) = e["seasonNumber"].as_u64() {
                seasons.entry(n).or_default().push(e.clone())
            }
            flat.push(e);
        }
        out["episodes"] = Value::Array(flat);
        if !seasons.is_empty() {
            out["seasons"] = Value::Array(
                seasons
                    .into_iter()
                    .map(|(n, mut episodes)| {
                        episodes.sort_by_key(|e| e["episodeNumber"].as_u64().unwrap_or(u64::MAX));
                        json!({"seasonNumber":n,"episodesCount":episodes.len(),"episodes":episodes})
                    })
                    .collect(),
            );
        }
    }
    strip_null(&mut out);
    out
}

pub(super) fn state(out: &mut Value, identity: bool, failed: bool, complete: bool) {
    let mut degraded = vec![];
    let mut warnings = vec![];
    if identity {
        degraded.push("identity");
        warnings.push(json!({"code":"STREAM_IDENTITY_DEGRADED","message":"One or more compatible streaming providers could not be queried without a confirmed identity mapping."}));
    }
    if failed {
        degraded.push("provider")
    }
    let mut targets = rows(&out["options"])
        .iter()
        .chain(
            rows(&out["episodes"])
                .iter()
                .flat_map(|e| rows(&e["options"])),
        )
        .peekable();
    let any = targets.peek().is_some();
    if targets.any(|o| o["availability"] == "unknown") {
        degraded.push("validation");
        warnings.push(json!({"code":"STREAM_VALIDATION_DEGRADED","message":"One or more discovered player options could not be validated reliably."}));
    }
    if !warnings.is_empty() {
        out["meta"]["warnings"] = Value::Array(warnings)
    }
    if complete {
        out["state"] = if degraded.is_empty() {
            json!({"status":if any{"complete"}else{"empty"}})
        } else {
            json!({"status":"degraded","degradedBy":degraded})
        };
    }
}
