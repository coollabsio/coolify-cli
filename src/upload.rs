//! Uploads in chunks, as Coolify's web UI sends them (Dropzone): backup
//! files for `database import`, and site archives for `deploy FOLDER`.

use crate::{
    api::Client,
    error::{Error, Result},
    ui::Ui,
};
use serde_json::Value;
use std::{
    hash::{BuildHasher, Hasher},
    io::{Read, Seek, SeekFrom},
};

/// The chunk size of an upload, as in Coolify's web UI.
const CHUNK: u64 = 10_000_000;

/// Where an upload goes, and its rules.
pub struct Upload<'a> {
    /// The API path that takes the chunks.
    pub endpoint: String,
    /// More form fields for each chunk.
    pub fields: Vec<(&'static str, String)>,
    /// The largest file that Coolify takes, and how to say it: `10 GiB`.
    pub limit: (u64, &'a str),
    /// What Ctrl+C during the upload leaves undone.
    pub stopped: &'a str,
}

/// Uploads a file in chunks with Dropzone's fields, as Coolify's web UI
/// does, and returns the answer to the last chunk.
pub fn chunks(client: &Client, label: &str, path: &str, upload: &Upload, ui: Ui) -> Result<Value> {
    let fail =
        |e: std::io::Error| Error::config(format!("Couldn't read {path}.")).cause(e.to_string());
    let mut file = std::fs::File::open(path).map_err(fail)?;
    let size = file.metadata().map_err(fail)?.len();
    if size == 0 {
        return Err(Error::config(format!("{path} is empty.")));
    }
    if size > upload.limit.0 {
        return Err(Error::config(format!(
            "{path} is larger than the {} that Coolify takes.",
            upload.limit.1
        )));
    }
    let name: String = std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("backup")
        .chars()
        .filter(|c| !c.is_control() && *c != '"')
        .collect();
    let id = upload_id();
    let boundary = boundary()?;
    let chunks = size.div_ceil(CHUNK);
    let mut answer = Value::Null;
    for index in 0..chunks {
        let offset = index * CHUNK;
        let length = CHUNK.min(size - offset);
        let mut chunk = Vec::with_capacity(usize::try_from(length).unwrap_or(0));
        file.seek(SeekFrom::Start(offset)).map_err(fail)?;
        (&mut file)
            .take(length)
            .read_to_end(&mut chunk)
            .map_err(fail)?;
        // A file that changes during the upload would arrive cut or mixed.
        if chunk.len() as u64 != length {
            return Err(Error::config(format!(
                "{path} changed during the upload. Nothing was imported."
            )));
        }
        let mut fields = vec![
            ("upload_id", id.clone()),
            ("dzuuid", id.clone()),
            ("dzchunkindex", index.to_string()),
            ("dztotalchunkcount", chunks.to_string()),
            ("dztotalfilesize", size.to_string()),
            ("dzchunksize", CHUNK.to_string()),
            ("dzchunkbyteoffset", offset.to_string()),
        ];
        fields.extend(upload.fields.iter().cloned());
        let body = multipart(&boundary, &fields, &name, &chunk);
        let client = client.clone();
        let content_type = format!("multipart/form-data; boundary={boundary}");
        let path = upload.endpoint.clone();
        let message = format!(
            "Uploading {name} to {label}: part {} of {chunks}…",
            index + 1
        );
        let reply = ui
            .check(&message, move || client.upload(&path, &content_type, body))
            .map_err(|e| {
                if e.kind() == crate::error::Kind::Cancelled {
                    Error::cancelled(format!(
                        "Stopped. The upload isn't complete, and {}.",
                        upload.stopped
                    ))
                } else {
                    e
                }
            })?;
        answer = serde_json::from_slice(&reply).unwrap_or(Value::Null);
    }
    Ok(answer)
}

/// A random version 4 UUID for the upload, from the standard library's
/// random hash keys.
fn upload_id() -> String {
    let random = || {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        hasher.finish()
    };
    let bits = (u128::from(random()) << 64 | u128::from(random())) & !(0xF << 76) & !(0x3 << 62)
        | 0x4 << 76
        | 0x2 << 62;
    let hex = format!("{bits:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// A multipart/form-data body with text fields and one file part.
/// The multipart boundary of one upload: random, so content that someone
/// planted in the backup file can't end the file part and add form fields.
fn boundary() -> Result<String> {
    let mut bytes = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
        .map_err(|_| Error::config("The system gave no random numbers for the upload."))?;
    Ok(format!("coolify-cli-{:032x}", u128::from_be_bytes(bytes)))
}

fn multipart(
    boundary: &str,
    fields: &[(&str, String)],
    file_name: &str,
    content: &[u8],
) -> Vec<u8> {
    let mut body = Vec::with_capacity(content.len() + 1024);
    for (name, value) in fields {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(content);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

#[cfg(test)]
mod tests {
    use super::{boundary, multipart, upload_id};

    #[test]
    fn upload_ids_are_version_4_uuids() {
        let id = upload_id();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"), "{id}");
        assert_ne!(upload_id(), id);
    }

    #[test]
    fn multipart_bodies_end_with_the_boundary() {
        let boundary = boundary().unwrap();
        assert_eq!(boundary.len(), "coolify-cli-".len() + 32);
        assert_ne!(super::boundary().unwrap(), boundary);
        let body = multipart(
            &boundary,
            &[("upload_id", "u1".into())],
            "dump.sql",
            b"DATA",
        );
        let text = String::from_utf8(body).unwrap();
        assert!(text.starts_with(&format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"upload_id\"\r\n\r\nu1\r\n"
        )));
        assert!(text.contains(
            "filename=\"dump.sql\"\r\nContent-Type: application/octet-stream\r\n\r\nDATA\r\n"
        ));
        assert!(text.ends_with(&format!("--{boundary}--\r\n")));
    }
}
