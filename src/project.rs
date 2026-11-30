use crate::{api::Client, error::Result, ui::Ui};
use console::style;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A project from `GET /projects` (API schema `Project`).
#[derive(Deserialize, Serialize)]
pub struct Project {
    pub uuid: String,
    pub name: String,
    /// The schema says string, but Coolify returns null for an empty description.
    pub description: Option<String>,
    /// Other API fields, kept for JSON output.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

pub fn list(client: &Client, ui: Ui, json: bool) -> Result<()> {
    let projects: Vec<Project> = ui.spin("Loading projects", || client.get("/projects"))?;
    if json {
        println!(
            "{}",
            serde_json::to_string(&projects).expect("projects serialize to JSON")
        );
        return Ok(());
    }
    if ui.rich() && projects.is_empty() {
        eprintln!("  {}\n", style("No projects yet.").for_stderr().dim());
        return Ok(());
    }
    let rows: Vec<_> = projects
        .iter()
        .map(|p| {
            let (uuid, name) = (p.uuid.escape_debug(), p.name.escape_debug());
            let description = p.description.as_deref().unwrap_or("").escape_debug();
            if ui.rich() {
                vec![
                    style(name).bold().to_string(),
                    style(uuid).dim().to_string(),
                    description.to_string(),
                ]
            } else {
                vec![uuid.to_string(), name.to_string(), description.to_string()]
            }
        })
        .collect();
    let header: &[&str] = if ui.rich() {
        &["NAME", "UUID", "DESCRIPTION"]
    } else {
        &["UUID", "NAME", "DESCRIPTION"]
    };
    ui.table(header, &rows);
    if ui.rich() {
        let count = match rows.len() {
            1 => "1 project".to_owned(),
            n => format!("{n} projects"),
        };
        eprintln!("\n  {}\n", crate::theme::dim().apply_to(count));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    /// The fields that `Project` reads must exist in the pinned API schema.
    #[test]
    fn project_matches_openapi() {
        let spec: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/openapi/coolify.json"))
                .unwrap(),
        )
        .unwrap();
        let ok = &spec["paths"]["/projects"]["get"]["responses"]["200"]["content"]["application/json"]
            ["schema"];
        assert_eq!(ok["type"], "array");
        assert_eq!(ok["items"]["$ref"], "#/components/schemas/Project");
        let fields = &spec["components"]["schemas"]["Project"]["properties"];
        for name in ["uuid", "name", "description"] {
            assert_eq!(fields[name]["type"], "string", "{name}");
        }
    }
}
