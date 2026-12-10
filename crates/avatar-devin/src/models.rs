use crate::cli::DevinCli;
use avatar_core::validate_model_id;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::process::Command;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    pub label: String,
    pub family: String,
    pub cost_summary: Option<String>,
    pub cost_label: String,
    pub is_free: bool,
    pub is_beta: bool,
}

fn compact_cost_label(cost_summary: Option<&str>, cost_tier: Option<&str>) -> (String, bool) {
    if let Some(tier) = cost_tier
        && tier.eq_ignore_ascii_case("free")
    {
        return ("free".to_string(), true);
    }
    let Some(summary) = cost_summary else {
        return (String::new(), false);
    };
    let input = extract_price(summary, "Input");
    let output = extract_price(summary, "Output");
    match (input, output) {
        (Some(input), Some(output)) => (format!("${input}/${output}"), false),
        _ => (String::new(), false),
    }
}

fn extract_price(summary: &str, segment: &str) -> Option<String> {
    let marker = format!(" / 1M {segment}");
    let end = summary.find(&marker)?;
    let before = &summary[..end];
    let start = before.rfind('$')? + 1;
    let price = before[start..].trim();
    if price.is_empty() || price.len() > 8 || !price.chars().all(|c| c.is_ascii_digit() || c == '.')
    {
        return None;
    }
    Some(
        price
            .trim_end_matches(".0")
            .trim_end_matches('.')
            .to_string(),
    )
}

pub fn parse_models_json(raw: &str) -> Result<Vec<ModelInfo>, String> {
    let json_start = raw
        .find('{')
        .ok_or_else(|| "model list output is not JSON".to_string())?;
    let value: Value = serde_json::from_str(&raw[json_start..])
        .map_err(|err| format!("cannot parse model list JSON: {err}"))?;
    let families = value
        .get("families")
        .and_then(Value::as_array)
        .ok_or_else(|| "model list JSON has no families array".to_string())?;

    let mut models = Vec::new();
    for family in families {
        let family_name = family
            .get("family_label")
            .or_else(|| family.get("slug"))
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let variants = family
            .get("variants")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for variant in variants {
            let Some(id) = variant.get("model_uid").and_then(Value::as_str) else {
                continue;
            };
            if !validate_model_id(id) {
                continue;
            }
            let label = variant
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or(id)
                .to_string();
            let cost_summary = variant
                .get("cost_summary")
                .and_then(Value::as_str)
                .map(str::to_string);
            let (cost_label, is_free) = compact_cost_label(
                cost_summary.as_deref(),
                variant.get("cost_tier").and_then(Value::as_str),
            );
            models.push(ModelInfo {
                id: id.to_string(),
                label,
                family: family_name.clone(),
                cost_summary,
                cost_label,
                is_free,
                is_beta: variant
                    .get("is_beta")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
    }
    models.sort_by(|left, right| {
        left.family
            .cmp(&right.family)
            .then(left.label.cmp(&right.label))
    });
    models.dedup_by(|left, right| left.id == right.id);
    Ok(models)
}

pub fn list_models(cli: &DevinCli) -> Result<Vec<ModelInfo>, String> {
    use std::io::Read as _;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    // A bare .output() blocks forever when the CLI hangs on the network —
    // the settings window then never fills its model list. Bound the wait
    // at 15s and kill the child on expiry. Both pipes are drained on reader
    // threads: a full pipe blocks the child on write while the poller waits
    // on exit, the classic deadlock that would fire the timeout on a
    // perfectly healthy child.
    let mut command = Command::new(cli.path());
    avatar_core::proc::silent(&mut command);
    let mut child = command
        .args(["models", "list", "--format", "json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()
        .map_err(|err| format!("cannot run devin models list: {err}"))?;
    let mut stdout_pipe = child.stdout.take().expect("stdout piped");
    let mut stderr_pipe = child.stderr.take().expect("stderr piped");
    let stdout_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_pipe.read_to_end(&mut buf);
        buf
    });
    let stderr_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + Duration::from_secs(15);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("cannot wait on devin models list: {err}"));
            }
        }
    };
    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();
    let Some(status) = status else {
        return Err("devin models list не ответил за 15 секунд — процесс остановлен".to_string());
    };
    if !status.success() {
        return Err(format!(
            "devin models list failed: {}",
            String::from_utf8_lossy(&stderr).trim()
        ));
    }
    parse_models_json(&String::from_utf8_lossy(&stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_cli_shape() {
        let raw = r#"{
          "families": [{
            "family_label": "Adaptive",
            "family_uid": "Adaptive",
            "slug": "adaptive",
            "aliases": [],
            "variants": [{
              "model_uid": "adaptive",
              "label": "Adaptive",
              "description": "Automatically balances quality and cost",
              "cost_summary": "$0.5 / 1M Input",
              "is_new": false,
              "is_beta": false
            }]
          }]
        }"#;
        let models = parse_models_json(raw).expect("parse");
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "adaptive");
        assert_eq!(models[0].family, "Adaptive");
        assert_eq!(models[0].cost_summary.as_deref(), Some("$0.5 / 1M Input"));
        assert_eq!(models[0].cost_label, "");
        assert!(!models[0].is_free);
    }

    #[test]
    fn skips_invalid_model_ids() {
        let raw = r#"{"families":[{"family_label":"X","variants":[{"model_uid":"bad id","label":"bad"}]}]}"#;
        assert!(parse_models_json(raw).expect("parse").is_empty());
    }

    #[test]
    fn paid_variant_gets_compact_in_out_label() {
        let raw = r#"{"families":[{"family_label":"SWE","variants":[{"model_uid":"swe-2-1-lightning","label":"SWE Lightning","cost_summary":"$5 / 1M Input · $0.5 / 1M Cached input · $25 / 1M Output","is_beta":false}]}]}"#;
        let models = parse_models_json(raw).expect("parse");
        assert_eq!(models[0].cost_label, "$5/$25");
        assert!(!models[0].is_free);
    }

    #[test]
    fn free_variant_detected_via_cost_tier() {
        let raw = r#"{"families":[{"family_label":"SWE","variants":[{"model_uid":"swe-2-1-medium","label":"SWE Medium","cost_tier":"Free","is_beta":false}]}]}"#;
        let models = parse_models_json(raw).expect("parse");
        assert_eq!(models[0].cost_label, "free");
        assert!(models[0].is_free);
    }

    #[test]
    fn fractional_prices_strip_trailing_zero() {
        let raw = r#"{"families":[{"family_label":"A","variants":[{"model_uid":"adaptive","label":"A","cost_summary":"$0.5 / 1M Input · $0.1 / 1M Cached input · $2 / 1M Output"}]}]}"#;
        let models = parse_models_json(raw).expect("parse");
        assert_eq!(models[0].cost_label, "$0.5/$2");
    }
}
