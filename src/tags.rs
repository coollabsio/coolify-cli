//! Tags of an application, service, or database: `coolify app tag`, and
//! later `service tag` and `database tag`.

use crate::{
    error::{Error, Result},
    resource::{self, Column, Noun, Owner, Target, col, put},
    ui::Ui,
};
use clap::Subcommand;
use serde_json::{Map, Value};
use ureq::http::Method;

const COLUMNS: &[Column] = &[col("UUID", "uuid"), col("NAME", "name")];

#[derive(Subcommand)]
pub enum Tag {
    /// List the tags.
    List(Target),
    /// Add one or more tags. A tag that doesn't exist yet is created.
    Add {
        #[command(flatten)]
        target: Target,
        /// The tag names.
        #[arg(required = true, value_parser = resource::text)]
        names: Vec<String>,
    },
    /// Remove a tag, by its name or UUID.
    Remove {
        #[command(flatten)]
        target: Target,
        /// The tag's name or UUID, from `tag list`.
        #[arg(value_parser = resource::text)]
        tag: String,
    },
}

pub fn run(owner: &Owner, command: Tag, ui: Ui, json: bool) -> Result<()> {
    match command {
        Tag::List(target) => {
            let (client, label) = crate::client(&target.api)?;
            let path = format!("{}/tags", owner.base(&target.uuid));
            resource::list(
                client,
                &label,
                ui,
                json,
                &Noun("tag", "tags"),
                &path,
                COLUMNS,
            )
        }
        Tag::Add { target, names } => {
            let mut body = Map::new();
            if let [name] = names.as_slice() {
                put(&mut body, "tag_name", Some(name));
            } else {
                put(&mut body, "tag_names", Some(&names));
            }
            let (client, label) = crate::client(&target.api)?;
            let path = format!("{}/tags", owner.base(&target.uuid));
            let message = format!("Added {}.", names.join(", "));
            let request = (Method::POST, path, Some(Value::Object(body)));
            resource::change(client, &label, ui, json, request, &message)?;
            Ok(())
        }
        Tag::Remove { target, tag } => {
            // The API removes a tag by its UUID; find it by UUID or name
            // among the resource's tags, on the same connection.
            let (client, label) = crate::client(&target.api)?;
            let base = format!("{}/tags", owner.base(&target.uuid));
            let tags = resource::fetch(
                client.clone(),
                ui,
                &format!("Looking up tags on {label}…"),
                base.clone(),
            )?;
            let found: Vec<&Value> = tags
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter(|t| t["uuid"] == tag.as_str() || t["name"] == tag.as_str())
                        .collect()
                })
                .unwrap_or_default();
            let [item] = found.as_slice() else {
                return Err(Error::not_found(format!(
                    "{} {} has no tag {tag}.",
                    owner.command, target.uuid
                ))
                .hint(format!(
                    "See its tags with coolify {} tag list {}.",
                    owner.command, target.uuid
                )));
            };
            let uuid = item["uuid"]
                .as_str()
                .and_then(|u| resource::uuid(u).ok())
                .ok_or_else(|| {
                    Error::api(format!("{label} sent an answer this CLI can't read."))
                })?;
            let name = item["name"].as_str().unwrap_or(&tag);
            let path = format!("{base}/{uuid}");
            let message = format!("Removed tag {name}.");
            resource::change(
                client,
                &label,
                ui,
                json,
                (Method::DELETE, path, None),
                &message,
            )?;
            Ok(())
        }
    }
}
