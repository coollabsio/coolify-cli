use crate::config::Config;
use serde_json::Value;
use std::{net::IpAddr, time::Duration};
use ureq::{Agent, http::Uri};

pub fn list(config: &Config, name: Option<&str>, json: bool) -> Result<(), String> {
    let row = config.select(name)?;
    let base = row["fqdn"].as_str().expect("validated on load");
    let uri: Uri = base.parse().map_err(|_| "invalid context URL")?;
    let host = uri.host().ok_or("missing context host")?;
    let local = host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if uri.scheme_str() != Some("https") && !local {
        return Err("use HTTPS for a remote Coolify instance".into());
    }
    let token = row["token"]
        .as_str()
        .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or("context has a missing or invalid API token")?;
    let mut builder = Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30)));
    if local {
        builder = builder.proxy(None);
    }
    let agent: Agent = builder.build().into();
    let mut response = agent
        .get(format!("{}/api/v1/projects", base.trim_end_matches('/')))
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/json")
        .call()
        .map_err(
            |_| "could not reach Coolify; check the address, TLS certificate, and connection",
        )?;
    if !response.status().is_success() {
        return Err(format!(
            "Coolify returned HTTP {}",
            response.status().as_u16()
        ));
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(16 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| "cannot read project list")?;
    let projects: Vec<Value> =
        serde_json::from_slice(&body).map_err(|_| "invalid project list JSON")?;
    for p in &projects {
        if !p["name"].is_string()
            || !p["uuid"].is_string()
            || !(p["description"].is_null() || p["description"].is_string())
        {
            return Err("invalid project in API response".into());
        }
    }
    if json {
        println!("{}", Value::Array(projects));
    } else {
        println!("UUID\tNAME\tDESCRIPTION");
        for p in projects {
            println!(
                "{}\t{}\t{}",
                p["uuid"].as_str().unwrap().escape_debug(),
                p["name"].as_str().unwrap().escape_debug(),
                p["description"].as_str().unwrap_or("").escape_debug()
            );
        }
    }
    Ok(())
}
