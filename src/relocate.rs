//! `move`, `migrate`, and `clone` of an application, service, or database.
//! The commands are the same; only the base path changes.

use crate::{
    error::Result,
    resource::{self, Owner, Target, put},
    ui::Ui,
};
use clap::Subcommand;
use serde_json::Map;
use ureq::http::Method;

#[derive(Subcommand)]
pub enum Relocate {
    /// Move the resource to another project or environment. Running
    /// containers don't change.
    Move {
        #[command(flatten)]
        target: Target,
        /// The environment to move to.
        #[arg(long, value_parser = resource::uuid)]
        environment_uuid: String,
    },
    /// Move the resource to another destination or server. It stops first,
    /// so it asks; --yes skips the question. Coolify has this only in
    /// development mode for now.
    Migrate {
        #[command(flatten)]
        target: Target,
        /// The destination to move to.
        #[arg(long, value_parser = resource::uuid)]
        destination: String,
        /// Also copy the data of the persistent volumes.
        #[arg(long)]
        migrate_volumes: bool,
        /// Don't ask. Needed without a terminal.
        #[arg(long, short)]
        yes: bool,
    },
    /// Copy the resource to a destination.
    Clone {
        #[command(flatten)]
        target: Target,
        /// The destination of the copy.
        #[arg(long, value_parser = resource::uuid)]
        destination: String,
        /// A name for the copy.
        #[arg(long)]
        name: Option<String>,
        /// Also copy the data of the volumes.
        #[arg(long)]
        clone_volumes: bool,
    },
}

pub fn run(owner: &Owner, command: Relocate, ui: Ui, json: bool) -> Result<()> {
    // `applications` is `application` in messages.
    let noun = owner.path.trim_end_matches('s');
    let send = |target: &Target, action: &str, body, message: &str| {
        let path = format!("{}/{action}", owner.base(&target.uuid));
        resource::change_at(
            &target.api,
            ui,
            json,
            (Method::POST, path, Some(body)),
            message,
        )
    };
    match command {
        Relocate::Move {
            target,
            environment_uuid,
        } => {
            let mut body = Map::new();
            put(&mut body, "environment_uuid", Some(&environment_uuid));
            let message = format!(
                "Moved {noun} {} to environment {environment_uuid}.",
                target.uuid
            );
            send(&target, "move", body, &message)?;
        }
        Relocate::Migrate {
            target,
            destination,
            migrate_volumes,
            yes,
        } => {
            let question = format!(
                "Move {noun} {} to destination {destination}? It stops first.",
                target.uuid
            );
            let command = format!("{} migrate", owner.command);
            resource::confirm(ui, yes, &command, &question)?;
            let mut body = Map::new();
            put(&mut body, "destination_uuid", Some(&destination));
            // Always sent: without it, Coolify copies the volumes.
            put(&mut body, "migrate_volumes", Some(migrate_volumes));
            let message = format!(
                "Started moving {noun} {} to destination {destination}.",
                target.uuid
            );
            send(&target, "migrate", body, &message).map_err(resource::migrate_error)?;
        }
        Relocate::Clone {
            target,
            destination,
            name,
            clone_volumes,
        } => {
            let mut body = Map::new();
            put(&mut body, "destination_uuid", Some(&destination));
            put(&mut body, "name", name);
            put(&mut body, "clone_volumes", clone_volumes.then_some(true));
            let message = format!("Copied {noun} {}.", target.uuid);
            let answer = send(&target, "clone", body, &message)?;
            resource::print_uuid(ui, json, &answer["uuid"], "The copy");
        }
    }
    Ok(())
}
