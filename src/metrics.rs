//! `metrics` and `traffic` of servers, applications, databases, and
//! services: what Sentinel records (Coolify v4.8). JSON output is the
//! answer of Coolify as it is; a table sums up each series.

use crate::{
    error::Result,
    resource::{self, Owner, Target, safe, unreadable},
    ui::{Face, Ui},
};
use clap::{Args, ValueEnum};
use serde_json::Value;

/// The time window of a metrics request.
#[derive(Args)]
pub struct Window {
    /// Minutes of history before now. Coolify's default is 10.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..), conflicts_with_all = ["from", "to"])]
    minutes: Option<u32>,
    /// The start of the history, in ISO 8601: 2026-11-20T08:00:00Z.
    #[arg(long)]
    from: Option<String>,
    /// The end of the history, in ISO 8601. The default is now.
    #[arg(long, requires = "from")]
    to: Option<String>,
}

impl Window {
    fn query(&self) -> Vec<String> {
        [
            self.minutes.map(|m| format!("minutes={m}")),
            self.from
                .as_deref()
                .map(|t| format!("from={}", resource::encode(t))),
            self.to
                .as_deref()
                .map(|t| format!("to={}", resource::encode(t))),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// A kind of server metric.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Kind {
    Cpu,
    Memory,
    Disk,
    Network,
    Load,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Memory => "memory",
            Self::Disk => "disk",
            Self::Network => "network",
            Self::Load => "load",
        }
    }
}

/// The time range of traffic analytics.
#[derive(Clone, Copy, ValueEnum)]
pub enum Range {
    #[value(name = "24h")]
    Day,
    #[value(name = "7d")]
    Week,
    #[value(name = "30d")]
    Month,
}

impl Range {
    fn name(self) -> &'static str {
        match self {
            Self::Day => "24h",
            Self::Week => "7d",
            Self::Month => "30d",
        }
    }
}

/// `server metrics`: CPU, memory, disk, network, and load of a server.
pub fn server(
    owner: &Owner,
    target: &mut Target,
    window: &Window,
    kinds: &[Kind],
    ui: Ui,
) -> Result<()> {
    let mut kinds: Vec<Kind> = kinds.iter().fold(Vec::new(), |mut all, &kind| {
        if !all.contains(&kind) {
            all.push(kind);
        }
        all
    });
    let mut query = window.query();
    if kinds.is_empty() {
        kinds = vec![Kind::Cpu, Kind::Memory];
    } else {
        let names: Vec<&str> = kinds.iter().map(|k| k.name()).collect();
        query.push(format!("types={}", names.join(",")));
    }
    let Some(value) = get(owner, target, "metrics", &query, ui)? else {
        return Ok(());
    };
    let mut rows = Vec::new();
    for kind in kinds {
        let series = &value[kind.name()];
        match kind {
            Kind::Cpu => rows.push(row("cpu", "%", series)),
            Kind::Memory => rows.push(row("memory", "%", series)),
            Kind::Disk => match series.as_object() {
                Some(mounts) => {
                    let mut mounts: Vec<_> = mounts.iter().collect();
                    mounts.sort_by_key(|(mount, _)| *mount);
                    for (mount, points) in mounts {
                        rows.push(row(&format!("disk {mount}"), "%", points));
                    }
                }
                None => rows.push(row("disk", "%", &Value::Null)),
            },
            Kind::Network => {
                rows.push(row("network rx", "B/s", &series["rx"]));
                rows.push(row("network tx", "B/s", &series["tx"]));
            }
            Kind::Load => {
                for name in ["load1", "load5", "load15"] {
                    rows.push(row(name, "", &series[name]));
                }
            }
        }
    }
    print_series(ui, &target.uuid, owner, &rows);
    Ok(())
}

/// `app metrics`, `database metrics`: CPU (percent) and memory (MB) of
/// the container.
pub fn container(owner: &Owner, target: &mut Target, window: &Window, ui: Ui) -> Result<()> {
    let Some(value) = get(owner, target, "metrics", &window.query(), ui)? else {
        return Ok(());
    };
    let rows = [
        row("cpu", "%", &value["cpu"]),
        row("memory", "MB", &value["memory"]),
    ];
    print_series(ui, &target.uuid, owner, &rows);
    Ok(())
}

/// `app traffic`, `service traffic`: requests from the proxy access log.
pub fn traffic(owner: &Owner, target: &mut Target, range: Range, ui: Ui) -> Result<()> {
    let query = [format!("range={}", range.name())];
    let Some(value) = get(owner, target, "traffic", &query, ui)? else {
        return Ok(());
    };
    if value["enabled"] == false {
        ui.say(
            Face::Idle,
            "Traffic analytics is off on the server of this resource.",
        );
        ui.note("Turn it on in the Sentinel settings of the server.");
        return Ok(());
    }
    let overview = &value["overview"];
    if ui.rich() && overview.is_object() {
        let about = |flag: &str| if value[flag] == true { " (about)" } else { "" };
        ui.say(
            Face::Happy,
            &format!(
                "{} requests from {}{} visitors in {}.",
                number(&overview["requests"]),
                number(&overview["unique_visitors"]),
                about("uniques_approximate"),
                range.name()
            ),
        );
        let latency = &overview["latency"];
        let status = &overview["status"];
        ui.note(&format!(
            "Errors {}%, latency p50 {} ms, p95 {} ms, p99 {} ms{}",
            decimal(&overview["error_rate"]),
            decimal(&latency["p50"]),
            decimal(&latency["p95"]),
            decimal(&latency["p99"]),
            about("latency_approximate"),
        ));
        ui.note(&format!(
            "Status 2xx {}, 3xx {}, 4xx {}, 5xx {}; in {}, out {}",
            number(&status["s2xx"]),
            number(&status["s3xx"]),
            number(&status["s4xx"]),
            number(&status["s5xx"]),
            bytes(&overview["bytes_in"]),
            bytes(&overview["bytes_out"]),
        ));
    }
    let mut rows = Vec::new();
    for path in value["top_paths"].as_array().into_iter().flatten() {
        let place = format!(
            "{}{}",
            path["domain"].as_str().unwrap_or_default(),
            path["path"].as_str().unwrap_or_default()
        );
        rows.push(vec![
            "path".to_owned(),
            safe(&place),
            number(&path["requests"]),
            bytes(&path["bytes_out"]),
        ]);
    }
    if let Some(breakdowns) = value["breakdowns"].as_object() {
        let mut breakdowns: Vec<_> = breakdowns.iter().collect();
        breakdowns.sort_by_key(|(dimension, _)| *dimension);
        for (dimension, items) in breakdowns {
            for item in items.as_array().into_iter().flatten() {
                rows.push(vec![
                    safe(dimension),
                    resource::cell(&item["value"]),
                    number(&item["requests"]),
                    bytes(&item["bytes_out"]),
                ]);
            }
        }
    }
    ui.table(&["GROUP", "VALUE", "REQUESTS", "BYTES OUT"], &rows);
    if let Some(attribution) = value["attribution"].as_str() {
        ui.note(attribution);
    }
    Ok(())
}

/// Asks for `/{owner}/{uuid}/{what}?query`. With JSON output it prints the
/// answer and gives `None`.
fn get(
    owner: &Owner,
    target: &mut Target,
    what: &str,
    query: &[String],
    ui: Ui,
) -> Result<Option<Value>> {
    let (client, label) = target.connect(owner)?;
    let mut path = format!("{}/{what}", owner.base(&target.uuid));
    if !query.is_empty() {
        path = format!("{path}?{}", query.join("&"));
    }
    let message = format!("Looking up the {what} on {label}…");
    let value = resource::fetch(client, ui, &message, path)?;
    if !value.is_object() {
        return Err(unreadable(&label));
    }
    if ui.json() {
        outln!("{value}");
        return Ok(None);
    }
    Ok(Some(value))
}

fn print_series(ui: Ui, uuid: &str, owner: &Owner, rows: &[Vec<String>]) {
    ui.say(
        Face::Happy,
        &format!("Metrics of {} {}.", owner.command, safe(uuid)),
    );
    ui.table(
        &["SERIES", "UNIT", "POINTS", "LATEST", "AVERAGE", "MAX"],
        rows,
    );
}

/// One row of the metrics table: a series of `[unix_ms, value]` points
/// summed up.
fn row(name: &str, unit: &str, series: &Value) -> Vec<String> {
    let values: Vec<f64> = series
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|point| point.get(1)?.as_f64())
        .collect();
    let (latest, average, max) = match values.last() {
        Some(&latest) => (
            format!("{latest:.2}"),
            format!(
                "{:.2}",
                values.iter().sum::<f64>()
                    / f64::from(u32::try_from(values.len()).unwrap_or(u32::MAX))
            ),
            format!("{:.2}", values.iter().copied().fold(f64::MIN, f64::max)),
        ),
        None => Default::default(),
    };
    vec![
        safe(name),
        unit.to_owned(),
        values.len().to_string(),
        latest,
        average,
        max,
    ]
}

fn number(value: &Value) -> String {
    value.as_i64().map_or_else(String::new, |n| n.to_string())
}

fn decimal(value: &Value) -> String {
    value
        .as_f64()
        .map_or_else(String::new, |n| format!("{n:.2}"))
}

/// A byte count with binary units: 14365 is 14.0 KiB.
fn bytes(value: &Value) -> String {
    let Some(count) = value.as_u64() else {
        return String::new();
    };
    let mut unit = 0;
    let mut size = 1u128;
    while unit < 5 && u128::from(count) >= size * 1024 {
        size *= 1024;
        unit += 1;
    }
    if unit == 0 {
        return format!("{count} B");
    }
    // Tenths, rounded.
    let tenths = (u128::from(count) * 10 + size / 2) / size;
    format!(
        "{}.{} {}iB",
        tenths / 10,
        tenths % 10,
        ["", "K", "M", "G", "T", "P"][unit]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_series_is_summed_up() {
        let series = json!([[1, 1.0], [2, 4.0], [3, 2.5]]);
        assert_eq!(
            row("cpu", "%", &series),
            ["cpu", "%", "3", "2.50", "2.50", "4.00"]
        );
        assert_eq!(row("cpu", "%", &Value::Null), ["cpu", "%", "0", "", "", ""]);
    }

    #[test]
    fn byte_counts_have_binary_units() {
        assert_eq!(bytes(&json!(512)), "512 B");
        assert_eq!(bytes(&json!(14365)), "14.0 KiB");
        assert_eq!(bytes(&json!(3 * 1024 * 1024)), "3.0 MiB");
        assert_eq!(bytes(&Value::Null), "");
    }
}
