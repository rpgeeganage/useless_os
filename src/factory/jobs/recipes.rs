//! Compile only local owner material. An activation never installs repository YAML.
use super::{
    workflow::{device_file, Spec},
    *,
};
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    template: String,
    source: managed::Project,
    holdouts: Value,
}

pub(super) fn compile(home: &Home, name: &str) -> Result<(Spec, String), String> {
    let raw = device_file(
        home,
        &format!("factory/pipelines/{name}/recipe.json"),
        65536,
    )
    .map_err(|_| "pipeline_unavailable")?;
    let recipe: Recipe = serde_json::from_slice(&raw).map_err(|_| "invalid_recipe")?;
    name_of(Some(&recipe.template))?;
    if recipe.source.archive_sha256.is_none() {
        return Err("archive_pin_required".into());
    }
    let template = device_file(
        home,
        &format!("factory/templates/{}.json", recipe.template),
        65536,
    )?;
    let mut body: Value = serde_json::from_slice(&template).map_err(|_| "invalid_template")?;
    if !body.is_object() || body.get("source").is_some() || body.get("holdouts").is_some() {
        return Err("invalid_template".into());
    }
    body["source"] = json!(recipe.source);
    body["holdouts"] = recipe.holdouts;
    let spec: Spec = serde_json::from_value(body).map_err(|_| "invalid_recipe")?;
    Ok((spec, evidence::hash(&[raw, vec![0], template].concat())))
}

pub(super) fn active(home: &Home, name: &str, digest: &str) -> bool {
    device_file(
        home,
        &format!("factory/pipelines/{name}/activation.json"),
        8192,
    )
    .ok()
    .and_then(|v| serde_json::from_slice::<Value>(&v).ok())
    .is_some_and(|v| v["workflow_sha256"] == digest)
}

pub(super) fn activate(home: &Home, name: &str, digest: &str, plan: &Value) -> Result<(), String> {
    let (spec, current, recipe) = workflow::definition(home, name)?;
    if current != digest {
        return Err("workflow_changed".into());
    }
    let mut source = spec.source;
    if source.archive_sha256.is_none() {
        source.archive_sha256 = plan["source_sha256"].as_str().map(String::from);
    }
    if plan["ready"] != true
        || plan["source"] != json!(source)
        || plan["source_sha256"] != json!(source.archive_sha256)
    {
        return Err("preparation_mismatch".into());
    }
    if recipe && !active(home, name, digest) {
        let path = paths::confined_join(
            &home.root,
            Path::new(&format!("factory/pipelines/{name}/activation.json")),
        )?;
        crate::state::write_private(&path,&json!({"workflow_sha256":digest,"archive_sha256":source.archive_sha256,"pins":plan["inventory"]["sources"]}).to_string()).map_err(error)?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Specialist {
    name: String,
    roles: Vec<String>,
    builders: Vec<String>,
    rank: u16,
    enabled: bool,
    #[serde(default)]
    trials: u32,
    #[serde(default)]
    accepted: u32,
    #[serde(default, rename = "costMicros")]
    cost_micros: Option<u32>,
}

pub(super) fn select(home: &Home, roles: &mut Value, build: &Value) -> Result<String, String> {
    let raw = device_file(home, "factory/specialists.json", 32768)?;
    let mut candidates: Vec<Specialist> =
        serde_json::from_slice(&raw).map_err(|_| "invalid_specialists")?;
    if candidates.len() > 64 {
        return Err("invalid_specialists".into());
    }
    if candidates.iter().any(|c| c.accepted > c.trials) {
        return Err("invalid_specialist_history".into());
    }
    // Within an owner's priority band prefer the smoothed acceptance rate,
    // breaking ties by quoted price. A deployment pins this frozen roster.
    candidates.sort_by_key(|c| {
        let score = 10000 * (u64::from(c.accepted) + 1) / (u64::from(c.trials) + 2);
        (
            c.rank,
            std::cmp::Reverse(score),
            c.cost_micros.unwrap_or(u32::MAX),
            c.name.clone(),
        )
    });
    let mut used: BTreeSet<String> = roles
        .as_object()
        .ok_or("invalid_roles")?
        .values()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    let mut binding = vec![evidence::hash(&raw)];
    for role in ["planner", "builder", "reviewer", "secondReviewer"] {
        if roles[role] != "auto" {
            continue;
        }
        let mut chosen = false;
        for c in &candidates {
            if !c.enabled
                || used.contains(&c.name)
                || name_of(Some(&c.name)).is_err()
                || !c.roles.iter().any(|r| r == role)
                || !c.builders.iter().any(|v| build == v)
            {
                continue;
            }
            if c.name != "resident" {
                let Ok(config) =
                    device_file(home, &format!("factory/agents/{}.json", c.name), 4096)
                else {
                    continue;
                };
                if serde_json::from_slice::<integrations::Endpoint>(&config).is_err() {
                    continue;
                }
                binding.push(evidence::hash(&config));
            }
            roles[role] = json!(c.name);
            used.insert(c.name.clone());
            chosen = true;
            break;
        }
        if !chosen {
            return Err(format!("missing_specialist_{role}"));
        }
    }
    binding.push(roles.to_string());
    Ok(evidence::hash(binding.join(":").as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranked_specialists_must_be_distinct_and_enabled_for_the_builder() {
        let tmp = tempfile::tempdir().unwrap();
        let home = Home::new(tmp.path());
        let mut roster = vec![];
        for (i, name) in ["offline", "wrong", "missing", "first", "second"]
            .iter()
            .enumerate()
        {
            let entry = json!({"name":name,"builders":[if i==1{"rust"}else{"go"}],
                  "rank":i,"roles":["reviewer","secondReviewer"],"enabled":i!=0});
            roster.push(entry);
            if i != 2 {
                crate::state::write_private(
                    &home.root.join(format!("factory/agents/{name}.json")),
                    r#"{"url":"https://example.invalid"}"#,
                )
                .unwrap();
            }
        }
        let config = home.root.join("factory/specialists.json");
        let mut roles = json!({"reviewer":"auto","secondReviewer":"auto"});
        crate::state::write_private(&config, &json!(roster).to_string()).unwrap();
        select(&home, &mut roles, &json!("go")).unwrap();
        assert_eq!(roles, json!({"reviewer":"first","secondReviewer":"second"}));
        for i in [3, 4] {
            roster[i]["rank"] = json!(1);
            roster[i]["trials"] = json!(10);
        }
        roster[3]["accepted"] = json!(7);
        roster[4]["accepted"] = json!(8);
        crate::state::write_private(&config, &json!(roster).to_string()).unwrap();
        roles = json!({"reviewer":"auto","secondReviewer":"auto"});
        select(&home, &mut roles, &json!("go")).unwrap();
        assert_eq!(roles["reviewer"], "second");
        roster[3]["accepted"] = json!(8);
        roster[3]["costMicros"] = json!(100);
        roster[4]["costMicros"] = json!(200);
        crate::state::write_private(&config, &json!(roster).to_string()).unwrap();
        roles = json!({"reviewer":"auto","secondReviewer":"auto"});
        select(&home, &mut roles, &json!("go")).unwrap();
        assert_eq!(roles["reviewer"], "first");
        roles["secondReviewer"] = json!("auto");
        roster.pop();
        crate::state::write_private(&config, &json!(roster).to_string()).unwrap();
        assert!(select(&home, &mut roles, &json!("go")).is_err());
    }
}
