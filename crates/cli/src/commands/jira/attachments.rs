//! Jira attachment operations: list, get, download (single and bulk), upload, delete.
//!
//! Download goes through `ApiClient::get_bytes` against
//! `/rest/api/3/attachment/content/{id}`. That endpoint answers with a 302 to a
//! short-lived signed URL on Atlassian's media host; reqwest follows it and
//! strips the `Authorization` header on the cross-host hop, which is what we
//! want since the redirect target carries its own token. Going through
//! `ApiClient` also keeps the same-origin check, retries and rate limiting.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use atlassian_cli_api::path::encode_path_segment;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::utils::JiraContext;
use crate::commands::attachment_download::{
    resolve_download_path, resolve_single_target, safe_filename, write_stdout, DownloadRow,
    TargetSpec, UsedNames,
};
use crate::commands::common::{render_success, write_bytes, MutationResult};

// ---------------------------------------------------------------------------
// Model (shared with `jira issue get`)
// ---------------------------------------------------------------------------

/// One Jira attachment, as returned both by `/rest/api/3/attachment/{id}` and
/// inside an issue's `attachment` field.
///
/// Jira returns `id` as a number in some responses and a string in others;
/// `de_id_to_string` normalizes both. Every field is optional so a single
/// missing or null property never aborts the parse of a whole issue.
#[derive(Deserialize, Serialize)]
pub(super) struct JiraAttachment {
    #[serde(
        default,
        deserialize_with = "de_id_to_string",
        skip_serializing_if = "Option::is_none"
    )]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(rename = "mimeType", default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<AttachmentAuthor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct AttachmentAuthor {
    #[serde(
        rename = "displayName",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub display_name: Option<String>,
}

/// Deserialize a value that may be a JSON string, number, or null into an
/// `Option<String>` (used for Jira's number-or-string attachment `id`).
fn de_id_to_string<'de, D>(deserializer: D) -> std::result::Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    Ok(value.and_then(|v| match v {
        Value::String(s) => Some(s),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }))
}

/// Render an attachments section for markdown `issue get`. Empty string when the
/// issue has no attachments.
pub(super) fn attachments_markdown(attachments: &[JiraAttachment]) -> String {
    if attachments.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "\n\n## Attachments\n\n| Filename | Size | ID | URL |\n| --- | --- | --- | --- |\n",
    );
    for a in attachments {
        let filename = a.filename.as_deref().unwrap_or("");
        let size = a.size.map(|s| s.to_string()).unwrap_or_default();
        let id = a.id.as_deref().unwrap_or("");
        let url = a.content.as_deref().unwrap_or("");
        out.push_str(&format!("| {filename} | {size} | {id} | {url} |\n"));
    }
    out
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

/// Reject issue keys and attachment ids that could alter the request we build.
///
/// The multipart upload path formats its URL by hand and so never passes through
/// `ApiClient`'s same-origin check. The host cannot change (the value sits
/// mid-path), but `/`, `..`, `?`, `#` and percent escapes would change which
/// path or query the request actually hits.
fn validate_ref(kind: &str, value: &str) -> Result<()> {
    if value.is_empty() {
        bail!("{kind} must not be empty");
    }
    if !value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        bail!("Invalid {kind} '{value}': expected letters, digits, '-' or '_' only");
    }
    Ok(())
}

/// Basename of a local upload path, for the multipart `filename=` parameter.
fn upload_part_name(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .unwrap_or("attachment")
        .to_string()
}

// ---------------------------------------------------------------------------
// Rows
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct AttachmentRow<'a> {
    id: &'a str,
    filename: &'a str,
    size: u64,
    mime_type: &'a str,
    author: &'a str,
    created: &'a str,
}

fn attachment_row(a: &JiraAttachment) -> AttachmentRow<'_> {
    AttachmentRow {
        id: a.id.as_deref().unwrap_or(""),
        filename: a.filename.as_deref().unwrap_or(""),
        size: a.size.unwrap_or(0),
        mime_type: a.mime_type.as_deref().unwrap_or(""),
        author: a
            .author
            .as_ref()
            .and_then(|u| u.display_name.as_deref())
            .unwrap_or(""),
        created: a.created.as_deref().unwrap_or(""),
    }
}

// ---------------------------------------------------------------------------
// Plumbing
// ---------------------------------------------------------------------------

async fn fetch_issue_attachments(
    ctx: &JiraContext<'_>,
    issue_key: &str,
) -> Result<Vec<JiraAttachment>> {
    #[derive(Deserialize)]
    struct IssueAttachments {
        #[serde(default)]
        fields: AttachmentFields,
    }

    #[derive(Deserialize, Default)]
    struct AttachmentFields {
        #[serde(default)]
        attachment: Vec<JiraAttachment>,
    }

    let response: IssueAttachments = ctx
        .client
        .get(&format!("/rest/api/3/issue/{issue_key}?fields=attachment"))
        .await
        .with_context(|| format!("Failed to list attachments for issue {issue_key}"))?;

    Ok(response.fields.attachment)
}

async fn fetch_attachment_meta(
    ctx: &JiraContext<'_>,
    attachment_id: &str,
) -> Result<JiraAttachment> {
    ctx.client
        .get(&format!("/rest/api/3/attachment/{attachment_id}"))
        .await
        .with_context(|| format!("Failed to get attachment {attachment_id}"))
}

async fn fetch_attachment_bytes(ctx: &JiraContext<'_>, attachment_id: &str) -> Result<Vec<u8>> {
    ctx.client
        .get_bytes(&format!("/rest/api/3/attachment/content/{attachment_id}"))
        .await
        .with_context(|| format!("Failed to download attachment {attachment_id}"))
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

/// List the attachments on an issue.
pub async fn list_attachments(ctx: &JiraContext<'_>, issue_key: &str) -> Result<()> {
    validate_ref("issue key", issue_key)?;

    let attachments = fetch_issue_attachments(ctx, issue_key).await?;
    let rows: Vec<AttachmentRow<'_>> = attachments.iter().map(attachment_row).collect();

    ctx.renderer.render_list(&rows)
}

/// Show metadata for a single attachment.
pub async fn get_attachment(ctx: &JiraContext<'_>, attachment_id: &str) -> Result<()> {
    validate_ref("attachment id", attachment_id)?;

    let attachment = fetch_attachment_meta(ctx, attachment_id).await?;
    ctx.renderer.render(&attachment_row(&attachment))
}

/// Download one attachment's content.
pub async fn download_attachment(
    ctx: &JiraContext<'_>,
    attachment_id: &str,
    output: Option<&Path>,
    force: bool,
) -> Result<()> {
    validate_ref("attachment id", attachment_id)?;

    match resolve_single_target(output) {
        // Nothing but the bytes may reach stdout here: the stream has to stay
        // byte-exact for pipes. Logs go to stderr (see main::init_tracing).
        TargetSpec::Stdout => {
            let bytes = fetch_attachment_bytes(ctx, attachment_id).await?;
            write_stdout(&bytes)
        }
        // An explicit path needs no metadata call, so this is a single request.
        TargetSpec::Explicit(path) => {
            let bytes = fetch_attachment_bytes(ctx, attachment_id).await?;
            write_bytes(&path, &bytes, force)?;
            tracing::info!(%attachment_id, file = %path.display(), "Attachment downloaded");
            let message = format!(
                "Downloaded attachment {attachment_id} to {}",
                path.display()
            );
            render_success(
                ctx.renderer,
                &format!("✅ {message}"),
                &MutationResult::with_id(message.clone(), attachment_id),
            )
        }
        // Without --output the metadata call supplies the filename.
        TargetSpec::ServerNamedInCwd => {
            let meta = fetch_attachment_meta(ctx, attachment_id).await?;
            let raw = meta.filename.as_deref().unwrap_or("");
            let path = resolve_download_path(Path::new("."), raw, attachment_id);
            let bytes = fetch_attachment_bytes(ctx, attachment_id).await?;
            write_bytes(&path, &bytes, force)?;
            tracing::info!(%attachment_id, file = %path.display(), "Attachment downloaded");
            // The path, not the raw filename: the server chose the filename,
            // and control characters in it would reach the terminal.
            let message = format!(
                "Downloaded attachment {attachment_id} to {}",
                path.display()
            );
            render_success(
                ctx.renderer,
                &format!("✅ {message}"),
                &MutationResult::with_id(message.clone(), attachment_id),
            )
        }
    }
}

/// Download every attachment on an issue into a directory.
///
/// Sequential on purpose: concurrent fetches would sidestep the shared rate
/// limiter. Partial failures are reported per file and produce a non-zero exit.
pub async fn download_issue_attachments(
    ctx: &JiraContext<'_>,
    issue_key: &str,
    dir: Option<&Path>,
    force: bool,
) -> Result<()> {
    validate_ref("issue key", issue_key)?;

    let dir = dir.unwrap_or(Path::new("."));
    fs::create_dir_all(dir)
        .with_context(|| format!("Failed to create directory: {}", dir.display()))?;

    let attachments = fetch_issue_attachments(ctx, issue_key).await?;
    let total = attachments.len();
    let mut used = UsedNames::new();
    let mut rows: Vec<DownloadRow> = Vec::with_capacity(total);
    let mut failures = 0usize;

    for attachment in &attachments {
        let id = attachment.id.as_deref().unwrap_or("");
        let raw = attachment.filename.as_deref().unwrap_or("");

        // The id arrives straight from the server and is interpolated into both
        // a URL path and a filename, so it is checked before either use. A bad
        // id fails just its own row rather than the whole run.
        if let Err(err) = validate_ref("attachment id", id) {
            failures += 1;
            tracing::warn!(attachment_id = %id, error = %err, "Skipping attachment with unusable id");
            rows.push(DownloadRow::failed(id, safe_filename(raw, ""), "", &err));
            continue;
        }

        let name = used.claim(&safe_filename(raw, id), id);
        let path = dir.join(&name);

        let outcome = match fetch_attachment_bytes(ctx, id).await {
            Ok(bytes) => write_bytes(&path, &bytes, force).map(|()| bytes.len() as u64),
            Err(err) => Err(err),
        };

        match outcome {
            Ok(size) => {
                tracing::debug!(attachment_id = %id, file = %path.display(), size, "Attachment downloaded");
                rows.push(DownloadRow::ok(id, name, size, &path));
            }
            Err(err) => {
                failures += 1;
                tracing::warn!(attachment_id = %id, error = %err, "Attachment download failed");
                rows.push(DownloadRow::failed(
                    id,
                    name,
                    &path.display().to_string(),
                    &err,
                ));
            }
        }
    }

    ctx.renderer.render_list(&rows)?;

    if failures > 0 {
        bail!("{failures} of {total} attachment(s) failed to download");
    }
    Ok(())
}

/// Upload one or more files to an issue.
///
/// Multipart uploads go through the raw reqwest client, so unlike every other
/// command here they get no same-origin check, no retry and no rate limiting.
/// `validate_ref` on the issue key is the compensating control.
pub async fn upload_attachments(
    ctx: &JiraContext<'_>,
    issue_key: &str,
    files: &[PathBuf],
) -> Result<()> {
    validate_ref("issue key", issue_key)?;
    if files.is_empty() {
        bail!("At least one --file is required");
    }

    // The field name must be `file`, repeated once per upload.
    let mut form = reqwest::multipart::Form::new();
    for path in files {
        let content =
            fs::read(path).with_context(|| format!("Failed to read file: {}", path.display()))?;
        form = form.part(
            "file",
            reqwest::multipart::Part::bytes(content).file_name(upload_part_name(path)),
        );
    }

    // base_url() keeps its trailing slash, so trim before joining.
    let base_url = ctx.client.base_url().trim_end_matches('/').to_string();
    let mut request = ctx
        .client
        .http_client()
        .post(format!(
            "{base_url}/rest/api/3/issue/{}/attachments",
            encode_path_segment(issue_key)?
        ))
        .multipart(form)
        // Required by Jira to opt out of its XSRF check.
        .header("X-Atlassian-Token", "no-check");
    request = ctx.client.apply_auth(request);

    let response = request
        .send()
        .await
        .with_context(|| format!("Failed to upload attachments to issue {issue_key}"))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        bail!("Failed to upload attachments (HTTP {status}): {body}");
    }

    let uploaded: Vec<JiraAttachment> = response
        .json()
        .await
        .context("Failed to parse upload response")?;

    let names: Vec<&str> = uploaded
        .iter()
        .filter_map(|a| a.filename.as_deref())
        .collect();
    let ids: Vec<&str> = uploaded.iter().filter_map(|a| a.id.as_deref()).collect();

    tracing::info!(%issue_key, count = uploaded.len(), "Attachments uploaded");
    let message = format!(
        "Uploaded {} attachment(s) to {issue_key}: {}",
        uploaded.len(),
        names.join(", ")
    );
    render_success(
        ctx.renderer,
        &format!("✅ {message}"),
        &MutationResult::with_id(message.clone(), ids.join(",")),
    )
}

/// Delete an attachment.
pub async fn delete_attachment(
    ctx: &JiraContext<'_>,
    attachment_id: &str,
    force: bool,
) -> Result<()> {
    validate_ref("attachment id", attachment_id)?;

    if !force {
        println!(
            "⚠️  This will permanently delete attachment {attachment_id}. Use --force to confirm."
        );
        return Ok(());
    }

    ctx.client
        .delete_no_content(&format!(
            "/rest/api/3/attachment/{}",
            encode_path_segment(attachment_id)?
        ))
        .await
        .with_context(|| format!("Failed to delete attachment {attachment_id}"))?;

    tracing::info!(%attachment_id, "Attachment deleted successfully");
    render_success(
        ctx.renderer,
        &format!("✅ Deleted attachment: {attachment_id}"),
        &MutationResult::with_id(
            format!("Deleted attachment: {attachment_id}"),
            attachment_id,
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_ref_accepts_keys_and_ids() {
        assert!(validate_ref("issue key", "PROJ-123").is_ok());
        assert!(validate_ref("attachment id", "10001").is_ok());
    }

    #[test]
    fn validate_ref_rejects_path_and_query_manipulation() {
        for bad in [
            "PROJ/../admin",
            "..",
            "x@evil.com",
            "a%2F",
            "",
            "a b",
            "a?b",
            "a#b",
        ] {
            assert!(
                validate_ref("issue key", bad).is_err(),
                "{bad} should be rejected"
            );
        }
    }

    #[test]
    fn upload_part_name_uses_basename() {
        assert_eq!(upload_part_name(Path::new("./docs/a.png")), "a.png");
    }

    #[test]
    fn upload_part_name_handles_dotfile() {
        assert_eq!(upload_part_name(Path::new("/tmp/.env")), ".env");
    }

    #[test]
    fn upload_part_name_empty_path_falls_back() {
        assert_eq!(upload_part_name(Path::new("")), "attachment");
    }

    #[test]
    fn de_id_to_string_accepts_number_string_and_null() {
        let numeric: JiraAttachment = serde_json::from_str(r#"{"id": 10001}"#).unwrap();
        assert_eq!(numeric.id.as_deref(), Some("10001"));
        let string: JiraAttachment = serde_json::from_str(r#"{"id": "10001"}"#).unwrap();
        assert_eq!(string.id.as_deref(), Some("10001"));
        let null: JiraAttachment = serde_json::from_str(r#"{"id": null}"#).unwrap();
        assert!(null.id.is_none());
    }

    #[test]
    fn attachment_deserializes_author_and_created() {
        let a: JiraAttachment = serde_json::from_str(
            r#"{"id":"1","filename":"a.png","author":{"displayName":"Ada"},"created":"2026-08-01T10:00:00.000+0000"}"#,
        )
        .unwrap();
        let row = attachment_row(&a);
        assert_eq!(row.author, "Ada");
        assert_eq!(row.created, "2026-08-01T10:00:00.000+0000");
    }

    #[test]
    fn write_bytes_refuses_to_clobber_without_force() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.bin");
        write_bytes(&path, b"first", false).unwrap();

        let err = write_bytes(&path, b"second", false).unwrap_err();
        assert!(err.to_string().contains("already exists"), "got {err}");
        assert_eq!(fs::read(&path).unwrap(), b"first");

        write_bytes(&path, b"second", true).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
    }

    // create_new, unlike an exists() check, refuses to follow a symlink planted
    // at the target path.
    #[cfg(unix)]
    #[test]
    fn write_bytes_does_not_follow_a_symlink_without_force() {
        let dir = tempfile::tempdir().unwrap();
        let victim = dir.path().join("victim.txt");
        fs::write(&victim, b"original").unwrap();
        let link = dir.path().join("link.bin");
        std::os::unix::fs::symlink(&victim, &link).unwrap();

        let err = write_bytes(&link, b"attacker", false).unwrap_err();
        assert!(err.to_string().contains("already exists"), "got {err}");
        assert_eq!(fs::read(&victim).unwrap(), b"original");
    }

    #[test]
    fn attachment_row_tolerates_missing_fields() {
        let a: JiraAttachment = serde_json::from_str("{}").unwrap();
        let row = attachment_row(&a);
        assert_eq!(row.id, "");
        assert_eq!(row.size, 0);
        assert_eq!(row.author, "");
    }
}
