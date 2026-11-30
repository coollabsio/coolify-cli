use crate::{api::Client, error::Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A project from `GET /projects` (OpenAPI schema `Project`).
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

pub fn list(client: &Client, json: bool) -> Result<()> {
    let projects: Vec<Project> = client.get("/projects")?;
    if json {
        println!(
            "{}",
            serde_json::to_string(&projects).expect("projects serialize to JSON")
        );
    } else {
        println!("UUID\tNAME\tDESCRIPTION");
        for p in projects {
            println!(
                "{}\t{}\t{}",
                p.uuid.escape_debug(),
                p.name.escape_debug(),
                p.description.as_deref().unwrap_or("").escape_debug()
            );
        }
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
