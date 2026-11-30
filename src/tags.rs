//! Tags of an application, service, or database: `coolify app tag`, and
//! later `service tag` and `database tag`.

use crate::{
    error::Result,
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
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// Remove a tag.
    Remove {
        #[command(flatten)]
        target: Target,
        /// The tag, from `tag list`.
        #[arg(value_parser = resource::uuid)]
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
            let (client, label) = crate::client(&target.api)?;
            let path = format!("{}/tags/{tag}", owner.base(&target.uuid));
            let message = format!("Removed tag {tag}.");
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
