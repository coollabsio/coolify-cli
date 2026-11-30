use crate::{
    config::Config,
    error::{Error, Result},
};
use serde_json::Value;
use std::{net::IpAddr, time::Duration};
use ureq::{Agent, http::Uri};

pub fn list(config: &Config, name: Option<&str>, json: bool) -> Result<()> {
    let row = config.select(name)?;
    let base = row["fqdn"].as_str().expect("validated on load");
    let uri: Uri = base
        .parse()
        .map_err(|_| Error::Config("invalid context URL".into()))?;
    let host = uri
        .host()
        .ok_or_else(|| Error::Config("missing context host".into()))?;
    let local = host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if uri.scheme_str() != Some("https") && !local {
        return Err(Error::Config(
            "use HTTPS for a remote Coolify instance".into(),
        ));
    }
    let token = row["token"]
        .as_str()
        .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic()))
        .ok_or_else(|| Error::Config("context has a missing or invalid API token".into()))?;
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
        .map_err(|_| {
            Error::Network(
                "could not reach Coolify; check the address, TLS certificate, and connection"
                    .into(),
            )
        })?;
    let status = response.status().as_u16();
    match status {
        200..=299 => {}
        401 | 403 => {
            return Err(Error::Auth(format!(
                "Coolify rejected the API token (HTTP {status})"
            )));
        }
        404 => return Err(Error::NotFound(format!("Coolify returned HTTP {status}"))),
        _ => return Err(Error::Api(format!("Coolify returned HTTP {status}"))),
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(16 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| Error::Api("cannot read project list".into()))?;
    let projects: Vec<Value> = serde_json::from_slice(&body)
        .map_err(|_| Error::Api("invalid project list JSON".into()))?;
    for p in &projects {
        if !p["name"].is_string()
            || !p["uuid"].is_string()
            || !(p["description"].is_null() || p["description"].is_string())
        {
            return Err(Error::Api("invalid project in API response".into()));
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
