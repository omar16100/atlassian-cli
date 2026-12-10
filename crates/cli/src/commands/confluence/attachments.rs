use anyhow::{bail, Context, Result};
use atlassian_cli_api::path::encode_path_segment;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

use super::utils::{fetch_v2_list_with_state, ConfluenceContext};
use crate::commands::attachment_download::{
    resolve_download_path, resolve_single_target, safe_filename, write_stdout, DownloadRow,
    TargetSpec, UsedNames,
};
use crate::commands::common::{render_success, write_bytes, MutationResult};
use crate::query::UrlParamsBuilder;

// List attachments
pub async fn list_attachments(ctx: &ConfluenceContext<'_>, page_id: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct AttachmentsResponse {
        results: Vec<Attachment>,
    }

    #[derive(Deserialize)]
    struct Attachment {
        id: String,
        title: String,
        #[serde(rename = "fileSize")]
        file_size: i64,
        #[serde(rename = "mediaType")]
        media_type: String,
    }

    let response: AttachmentsResponse = ctx
        .client
        .get(&format!("/wiki/api/v2/pages/{}/attachments", page_id))
        .await
        .with_context(|| format!("Failed to list attachments for page {}", page_id))?;

    #[derive(Serialize)]
    struct Row<'a> {
        id: &'a str,
        title: &'a str,
        file_size: i64,
        media_type: &'a str,
    }

    let rows: Vec<Row<'_>> = response
        .results
        .iter()
        .map(|a| Row {
            id: a.id.as_str(),
            title: a.title.as_str(),
            file_size: a.file_size,
            media_type: a.media_type.as_str(),
        })
        .collect();

    ctx.renderer.render(&rows)
}

// Get attachment details
pub async fn get_attachment(ctx: &ConfluenceContext<'_>, attachment_id: &str) -> Result<()> {
    let attachment: Value = ctx
        .client
        .get(&format!("/wiki/api/v2/attachments/{}", attachment_id))
        .await
        .with_context(|| format!("Failed to get attachment {}", attachment_id))?;

    println!("{}", serde_json::to_string_pretty(&attachment)?);
    Ok(())
}

// Upload attachment
pub async fn upload_attachment(
    ctx: &ConfluenceContext<'_>,
    page_id: &str,
    file_path: &PathBuf,
    comment: Option<&str>,
) -> Result<()> {
    let file_content = fs::read(file_path)
        .with_context(|| format!("Failed to read file: {}", file_path.display()))?;

    let file_name = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("attachment");

    // Create multipart form data
    let form = reqwest::multipart::Form::new()
        .part(
            "file",
            reqwest::multipart::Part::bytes(file_content).file_name(file_name.to_string()),
        )
        .text("minorEdit", "true");

    let form = if let Some(c) = comment {
        form.text("comment", c.to_string())
    } else {
        form
    };

    // Note: This uses the raw reqwest client for multipart upload, so the
    // central path guard does not run. The page id is encoded here instead.
    // base_url() keeps its trailing slash, so trim before joining.
    let base_url = ctx.client.base_url().trim_end_matches('/');

    let mut request = ctx
        .client
        .http_client()
        .post(format!(
            "{}/wiki/rest/api/content/{}/child/attachment",
            base_url,
            encode_path_segment(page_id)?
        ))
        .multipart(form)
        .header("X-Atlassian-Token", "no-check");

    // Apply authentication
    request = ctx.client.apply_auth(request);

    let response = request
        .send()
        .await
        .with_context(|| format!("Failed to upload attachment to page {}", page_id))?;

    if !response.status().is_success() {
        let error_text = response.text().await.unwrap_or_default();
        return Err(anyhow::anyhow!(
            "Failed to upload attachment: {}",
            error_text
        ));
    }

    tracing::info!(%page_id, file = %file_name, "Attachment uploaded successfully");
    render_success(
        ctx.renderer,
        &format!("✅ Uploaded attachment '{file_name}' to page {page_id}"),
        &MutationResult::with_id(
            format!("Uploaded attachment '{file_name}' to page {page_id}"),
            page_id,
        ),
    )
}

/// Resolve an attachment's `downloadLink` into a path `ApiClient` can fetch.
///
/// The Confluence Cloud v2 API returns `downloadLink` relative to the `/wiki`
/// context path (e.g. `/download/attachments/{id}/{file}?version=1&api=v2`),
/// while `ApiClient` is rooted at the bare site origin and every Confluence
/// command spells `/wiki` itself. Concatenating base_url + downloadLink
/// therefore dropped the `/wiki` segment and every download 404'd.
///
/// Idempotent: a link that already carries `/wiki`, or an absolute URL, is
/// returned unchanged.
fn attachment_download_path(download_link: &str) -> String {
    if download_link.starts_with("http://")
        || download_link.starts_with("https://")
        || download_link == "/wiki"
        || download_link.starts_with("/wiki/")
    {
        return download_link.to_string();
    }
    format!("/wiki/{}", download_link.trim_start_matches('/'))
}

/// The fields of a v2 attachment a download needs. The single-attachment
/// endpoint and the page listing both return them.
///
/// Every field is optional, so one attachment with a missing or null field
/// fails only its own row of a `--page` download, not the whole listing.
#[derive(Deserialize)]
struct AttachmentDetail {
    #[serde(default)]
    id: Option<String>,
    #[serde(rename = "downloadLink", default)]
    download_link: Option<String>,
    #[serde(default)]
    title: Option<String>,
}

impl AttachmentDetail {
    fn id(&self) -> &str {
        self.id.as_deref().unwrap_or("")
    }

    fn title(&self) -> &str {
        self.title.as_deref().unwrap_or("")
    }
}

/// Fetch the bytes of one attachment.
///
/// Goes through ApiClient rather than a raw request: it applies auth, retries,
/// rate limiting and the same-origin (SSRF) check, matching bamboo's
/// download_artifact. The query string on downloadLink is preserved. The
/// download endpoint answers with a redirect to Atlassian's media host;
/// reqwest follows it and removes `Authorization` on the cross-host hop.
async fn fetch_attachment_bytes(
    ctx: &ConfluenceContext<'_>,
    attachment: &AttachmentDetail,
) -> Result<Vec<u8>> {
    let link = attachment
        .download_link
        .as_deref()
        .filter(|link| !link.is_empty())
        .with_context(|| format!("Attachment {} has no downloadLink", attachment.id()))?;
    ctx.client
        .get_bytes(&attachment_download_path(link))
        .await
        .with_context(|| format!("Failed to download attachment {}", attachment.id()))
}

/// Download one attachment.
///
/// `output` is a file path, `-` for stdout, or `None` for the attachment title
/// in the current directory. With `-` the bytes are the only thing written to
/// stdout, so `> file` and `| file -` get a clean stream. The rules match
/// `jira attachment download` (see `commands::attachment_download`).
pub async fn download_attachment(
    ctx: &ConfluenceContext<'_>,
    attachment_id: &str,
    output: Option<&Path>,
    force: bool,
) -> Result<()> {
    // Confluence has no fixed content URL for an attachment: the metadata gives
    // the downloadLink, so every target needs this request first.
    let attachment: AttachmentDetail = ctx
        .client
        .get(&format!(
            "/wiki/api/v2/attachments/{}",
            encode_path_segment(attachment_id)?
        ))
        .await
        .with_context(|| format!("Failed to get attachment {}", attachment_id))?;

    let path = match resolve_single_target(output) {
        TargetSpec::Stdout => {
            let bytes = fetch_attachment_bytes(ctx, &attachment).await?;
            write_stdout(&bytes)?;
            tracing::info!(%attachment_id, bytes = bytes.len(), "Attachment written to stdout");
            return Ok(());
        }
        TargetSpec::Explicit(path) => path,
        TargetSpec::ServerNamedInCwd => {
            resolve_download_path(Path::new("."), attachment.title(), attachment_id)
        }
    };

    let bytes = fetch_attachment_bytes(ctx, &attachment).await?;
    write_bytes(&path, &bytes, force)?;
    tracing::info!(%attachment_id, file = %path.display(), bytes = bytes.len(), "Attachment downloaded");
    // The path, not the raw title: the server chose the title, and control
    // characters in it would reach the terminal. `safe_filename` removed them
    // from the path.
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

/// Download every attachment of a page into `dir`.
///
/// All pages of the attachment listing are read. Sequential on purpose:
/// concurrent fetches would sidestep the shared rate limiter. A failed file
/// does not stop the others. The result is one row per attachment, and any
/// failure, or a listing that stopped before its end, exits non-zero.
pub async fn download_page_attachments(
    ctx: &ConfluenceContext<'_>,
    page_id: &str,
    dir: &Path,
    force: bool,
) -> Result<()> {
    let (attachments, truncated): (Vec<AttachmentDetail>, bool) = fetch_v2_list_with_state(
        ctx,
        &format!(
            "/wiki/api/v2/pages/{}/attachments",
            encode_path_segment(page_id)?
        ),
        UrlParamsBuilder::new(),
        Some(0),
    )
    .await
    .with_context(|| format!("Failed to list attachments for page {}", page_id))?;
    let total = attachments.len();
    tracing::info!(%page_id, total, truncated, "Listed the attachments of the page");

    // No directory for a page with no attachments.
    if total > 0 {
        fs::create_dir_all(dir)
            .with_context(|| format!("Failed to create directory: {}", dir.display()))?;
    }

    let mut used = UsedNames::new();
    let mut rows: Vec<DownloadRow> = Vec::with_capacity(total);
    let mut failures = 0usize;

    for attachment in &attachments {
        // `claim` filters the id before it goes into a file name, so a hostile
        // id cannot leave `dir`. The id is not part of any request path here:
        // the bytes come from downloadLink.
        let id = attachment.id();
        let name = used.claim(&safe_filename(attachment.title(), id), id);
        let path = dir.join(&name);

        let outcome = match fetch_attachment_bytes(ctx, attachment).await {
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
    tracing::info!(%page_id, downloaded = total - failures, failed = failures, "Page attachments downloaded");

    if truncated {
        bail!(
            "The attachment list of page {page_id} stopped before its end. \
             {} of the {total} listed attachment(s) were downloaded, \
             and the attachments after them were not.",
            total - failures
        );
    }
    if failures > 0 {
        bail!("{failures} of {total} attachment(s) failed to download");
    }
    Ok(())
}

// Delete attachment
pub async fn delete_attachment(
    ctx: &ConfluenceContext<'_>,
    attachment_id: &str,
    force: bool,
) -> Result<()> {
    if !force {
        println!(
            "⚠️  This will permanently delete attachment {}. Use --force to confirm.",
            attachment_id
        );
        return Ok(());
    }

    let _: Value = ctx
        .client
        .delete(&format!(
            "/wiki/api/v2/attachments/{}",
            encode_path_segment(attachment_id)?
        ))
        .await
        .with_context(|| format!("Failed to delete attachment {}", attachment_id))?;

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

    // Regression: the v2 API returns downloadLink relative to the /wiki context
    // (no /wiki prefix). ApiClient is rooted at the bare origin, so we insert /wiki.
    #[test]
    fn bare_relative_link_gets_wiki_prefix() {
        assert_eq!(
            attachment_download_path("/download/attachments/100/diagram.png"),
            "/wiki/download/attachments/100/diagram.png"
        );
    }

    // The real v2 downloadLink carries a query string; it must survive intact.
    #[test]
    fn query_string_is_preserved() {
        assert_eq!(
            attachment_download_path("/download/attachments/1/f.png?version=1&api=v2"),
            "/wiki/download/attachments/1/f.png?version=1&api=v2"
        );
    }

    // Idempotent: a link that already includes /wiki is left untouched.
    #[test]
    fn already_wiki_prefixed_link_is_unchanged() {
        let link = "/wiki/download/attachments/100/diagram.png";
        assert_eq!(attachment_download_path(link), link);
    }

    // Absolute links pass through. ApiClient::get_bytes then applies its
    // same-origin check, so a cross-host link is rejected rather than fetched.
    #[test]
    fn absolute_link_is_used_as_is() {
        let link = "https://example.atlassian.net/wiki/download/attachments/1/a.png";
        assert_eq!(attachment_download_path(link), link);
    }

    // Defensive: a link with no leading slash still produces a well-formed path.
    #[test]
    fn relative_link_without_leading_slash_is_handled() {
        assert_eq!(
            attachment_download_path("download/attachments/1/f.png"),
            "/wiki/download/attachments/1/f.png"
        );
    }

    // One attachment with a null or missing field must not fail the listing
    // of a whole page.
    #[test]
    fn attachment_detail_tolerates_null_and_missing_fields() {
        let detail: AttachmentDetail =
            serde_json::from_str(r#"{"id": null, "title": null}"#).unwrap();
        assert_eq!(detail.id(), "");
        assert_eq!(detail.title(), "");
        assert!(detail.download_link.is_none());
    }

    // No double slash even if the API ever returned one.
    #[test]
    fn double_leading_slash_is_normalised() {
        assert_eq!(
            attachment_download_path("//download/attachments/1/f.png"),
            "/wiki/download/attachments/1/f.png"
        );
    }
}
