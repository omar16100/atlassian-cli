use std::collections::HashMap;

use anyhow::{Context, Result};
use atlassian_cli_api::pagination::{fetch_paged, BitbucketPage, PageLimits};
use atlassian_cli_output::OutputFormat;
use serde::{Deserialize, Serialize};
use url::form_urlencoded;

use super::utils::{
    encode_path_segment, page_size_capped, warn_if_truncated, BitbucketContext,
    PULL_REQUEST_MAX_PAGE_SIZE,
};
use crate::commands::common::{render_success, MutationResult};

/// Information about a pull request for pipeline operations
#[derive(Debug, Clone)]
pub struct PullRequestInfo {
    pub source_branch: String,
    pub source_workspace: String,
    pub source_repo: String,
    pub state: String,
}

#[derive(Deserialize)]
pub(super) struct PullRequest {
    id: i64,
    title: String,
    state: String,
    author: User,
    source: PullRequestBranch,
    destination: PullRequestBranch,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    created_on: Option<String>,
    #[serde(default)]
    updated_on: Option<String>,
    #[serde(default)]
    comment_count: Option<i32>,
    #[serde(default)]
    task_count: Option<i32>,
    #[serde(default)]
    participants: Option<Vec<Participant>>,
    #[serde(default)]
    reviewers: Option<Vec<User>>,
}

#[derive(Deserialize, Clone)]
struct User {
    display_name: String,
    #[serde(default)]
    uuid: Option<String>,
}

#[derive(Deserialize)]
struct PullRequestBranch {
    branch: BranchRef,
    #[allow(dead_code)]
    #[serde(default)]
    repository: Option<Repository>,
}

#[derive(Deserialize)]
struct BranchRef {
    name: String,
}

#[derive(Deserialize, Clone)]
struct Repository {
    #[allow(dead_code)]
    #[serde(default)]
    full_name: Option<String>,
    #[serde(default)]
    workspace: Option<RepositoryWorkspace>,
    name: String,
}

#[derive(Deserialize, Clone)]
struct RepositoryWorkspace {
    slug: String,
}

#[derive(Deserialize, Clone)]
pub(super) struct Participant {
    #[serde(default)]
    approved: bool,
    user: User,
    role: String,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    participated_on: Option<String>,
}

/// Derive a human-friendly review status label from a participant's `approved`/`state` fields.
fn participant_status(approved: bool, state: Option<&str>) -> &'static str {
    match state {
        Some("approved") => "Approved",
        Some("changes_requested") => "Changes Requested",
        _ if approved => "Approved",
        _ => "No Response",
    }
}

#[derive(Serialize)]
struct ReviewerRow<'a> {
    name: &'a str,
    /// The value `pr create --reviewers` and `pr reviewers --add` expect.
    /// Without it, listing reviewers told you who they were but not how to
    /// name them to any other command, which is why reading a UUID meant
    /// driving a browser.
    uuid: &'a str,
    role: &'a str,
    status: &'a str,
    participated_on: &'a str,
}

/// Build the reviewer table rows. Only `role == REVIEWER` participants are kept unless
/// `show_all` is set, in which case commenters and other participants are included too.
fn reviewer_rows(participants: &[Participant], show_all: bool) -> Vec<ReviewerRow<'_>> {
    participants
        .iter()
        .filter(|p| show_all || p.role == "REVIEWER")
        .map(|p| ReviewerRow {
            name: p.user.display_name.as_str(),
            uuid: p.user.uuid.as_deref().unwrap_or(""),
            role: p.role.as_str(),
            status: participant_status(p.approved, p.state.as_deref()),
            participated_on: p.participated_on.as_deref().unwrap_or(""),
        })
        .collect()
}

#[derive(Serialize)]
struct ApproverRow<'a> {
    name: &'a str,
    uuid: &'a str,
    role: &'a str,
    participated_on: &'a str,
}

/// Build the approver rows for every participant who approved the pull request,
/// regardless of role (`REVIEWER` or `PARTICIPANT`).
fn approver_rows(participants: &[Participant]) -> Vec<ApproverRow<'_>> {
    participants
        .iter()
        .filter(|p| p.approved)
        .map(|p| ApproverRow {
            name: p.user.display_name.as_str(),
            uuid: p.user.uuid.as_deref().unwrap_or(""),
            role: p.role.as_str(),
            participated_on: p.participated_on.as_deref().unwrap_or(""),
        })
        .collect()
}

#[derive(Deserialize)]
struct Comment {
    id: i64,
    content: CommentContent,
    user: User,
    #[serde(default)]
    created_on: Option<String>,
    #[serde(default)]
    parent: Option<CommentParent>,
    #[serde(default)]
    inline: Option<Inline>,
    #[serde(default)]
    deleted: bool,
    #[serde(default)]
    resolution: Option<CommentResolution>,
}

#[derive(Deserialize)]
struct CommentContent {
    raw: String,
}

/// Present only on the root comment of a resolved thread.
#[derive(Deserialize)]
struct CommentResolution {}

#[derive(Deserialize)]
struct CommentParent {
    id: i64,
}

/// Inline anchor metadata returned by Bitbucket for a PR comment.
///
/// Present iff the comment is inline (attached to a file). `to` and `from`
/// are line numbers in the destination and source revisions respectively;
/// exactly one is set for a line-anchored comment, and both are `None` for
/// a file-level inline comment.
#[derive(Deserialize, Debug, Clone)]
struct Inline {
    #[serde(default)]
    path: String,
    #[serde(default)]
    to: Option<u32>,
    #[serde(default)]
    from: Option<u32>,
}

/// Render an inline anchor as a compact `path:line`, or `path` alone for a
/// file-level comment, or `""` for a top-level one.
///
/// A `to`/`from` of `0` is treated as "no line", to stay consistent with the
/// `--line >= 1` invariant: Bitbucket line numbers are 1-indexed, so a 0 in a
/// response is a sentinel or a mis-serialised field, not a real anchor.
fn format_comment_location(inline: Option<&Inline>) -> String {
    match inline {
        None => String::new(),
        Some(i) => match i.to.filter(|&n| n > 0).or(i.from.filter(|&n| n > 0)) {
            Some(line) => format!("{}:{}", i.path, line),
            None => i.path.clone(),
        },
    }
}

/// Which side of the diff a line-anchored inline comment attaches to.
///
/// - `New` (default): the destination revision, i.e. an added or unchanged
///   line. Sent as Bitbucket's `inline.to`.
/// - `Old`: the source revision, i.e. a removed line. Sent as `inline.from`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
pub enum Side {
    #[default]
    #[value(name = "new")]
    New,
    #[value(name = "old")]
    Old,
}

impl std::fmt::Display for Side {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Side::New => f.write_str("new"),
            Side::Old => f.write_str("old"),
        }
    }
}

#[derive(Serialize)]
struct CommentRow<'a> {
    id: i64,
    author: &'a str,
    content: &'a str,
    created: &'a str,
    parent: Option<i64>,
    /// Appended rather than inserted: JSON key order, CSV columns and table
    /// headers stay additive for anything already parsing this output.
    location: String,
    /// The state of the whole thread, so replies report it too.
    resolved: bool,
    deleted: bool,
}

fn comment_row(comment: &Comment, resolved: bool) -> CommentRow<'_> {
    CommentRow {
        id: comment.id,
        author: comment.user.display_name.as_str(),
        content: comment.content.raw.as_str(),
        created: comment.created_on.as_deref().unwrap_or(""),
        parent: comment.parent.as_ref().map(|parent| parent.id),
        location: format_comment_location(comment.inline.as_ref()),
        resolved,
        deleted: comment.deleted,
    }
}

/// Whether the thread containing `comment` is resolved, found by walking up to
/// its root. A parent missing from `by_id` ends the walk as unresolved.
fn thread_resolved(comment: &Comment, by_id: &HashMap<i64, &Comment>) -> bool {
    let mut current = comment;
    // Bounded so a parent cycle in a malformed response cannot loop forever.
    for _ in 0..=by_id.len() {
        if current.resolution.is_some() {
            return true;
        }
        match current.parent.as_ref().and_then(|p| by_id.get(&p.id)) {
            Some(parent) => current = parent,
            None => return false,
        }
    }
    false
}

fn comment_rows(comments: &[Comment], unresolved_only: bool) -> Vec<CommentRow<'_>> {
    let by_id: HashMap<i64, &Comment> = comments.iter().map(|c| (c.id, c)).collect();
    comments
        .iter()
        .map(|c| (c, thread_resolved(c, &by_id)))
        .filter(|&(_, resolved)| !(unresolved_only && resolved))
        .map(|(c, resolved)| comment_row(c, resolved))
        .collect()
}

/// Build the JSON body for a PR-comment POST.
///
/// Pure, so every shape is unit-testable without a mock server: top-level,
/// threaded reply, whole-file inline, and line-anchored inline on either side.
///
/// - `parent`: reply inside an existing thread.
/// - `inline_path`: makes the comment inline, i.e. attached to a file.
/// - `inline_line`: only meaningful with a path. Absent means a file-level
///   inline comment.
/// - `side`: only meaningful with a line. `New` sends `inline.to`, `Old` sends
///   `inline.from`.
fn comment_payload(
    content: &str,
    parent: Option<i64>,
    inline_path: Option<&str>,
    inline_line: Option<u32>,
    side: Side,
) -> serde_json::Value {
    let mut payload = serde_json::json!({
        "content": {
            "raw": content
        }
    });
    if let Some(parent) = parent {
        payload["parent"] = serde_json::json!({"id": parent});
    }
    if let Some(path) = inline_path {
        let mut inline = serde_json::json!({ "path": path });
        if let Some(line) = inline_line {
            match side {
                Side::New => inline["to"] = serde_json::json!(line),
                Side::Old => inline["from"] = serde_json::json!(line),
            }
        }
        payload["inline"] = inline;
    }
    payload
}

pub async fn list_pull_requests(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    slug: &str,
    state: &str,
    limit: usize,
) -> Result<()> {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("state", state)
        .append_pair(
            "pagelen",
            &page_size_capped(limit, PULL_REQUEST_MAX_PAGE_SIZE).to_string(),
        )
        .finish();
    let path = format!("/2.0/repositories/{workspace}/{slug}/pullrequests?{query}");

    let (pull_requests, page) = fetch_paged::<BitbucketPage<PullRequest>>(
        &ctx.client,
        &path,
        PageLimits::from_cli_limit(limit),
    )
    .await
    .with_context(|| format!("Failed to list pull requests for {workspace}/{slug}"))?;
    warn_if_truncated(&page, pull_requests.len(), "pull requests");

    let rows: Vec<PrListRow<'_>> = pull_requests.iter().map(pr_list_row).collect();

    if rows.is_empty() {
        ctx.verify_auth().await?;
        tracing::info!(workspace, slug, "No pull requests found");
    }

    ctx.renderer
        .render_list_or_empty(&rows, "No pull requests found")
}

pub async fn get_pull_request(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    pr_id: i64,
) -> Result<()> {
    let path = format!("/2.0/repositories/{workspace}/{repo_slug}/pullrequests/{pr_id}");
    let pr: PullRequest = ctx.client.get(&path).await.with_context(|| {
        format!("Failed to fetch pull request {pr_id} from {workspace}/{repo_slug}")
    })?;

    let participants = pr.participants.clone().unwrap_or_default();
    ctx.renderer
        .render(&pr_view(&pr, &participants, ctx.renderer.format()))
}

/// One row of `pr list`. The keys are listed in the help of the command from
/// `output_keys::PR_LIST`, and a test compares the two.
#[derive(Serialize)]
pub(super) struct PrListRow<'a> {
    id: i64,
    title: &'a str,
    state: &'a str,
    author: &'a str,
    source: &'a str,
    destination: &'a str,
}

pub(super) fn pr_list_row(pr: &PullRequest) -> PrListRow<'_> {
    PrListRow {
        id: pr.id,
        title: pr.title.as_str(),
        state: pr.state.as_str(),
        author: pr.author.display_name.as_str(),
        source: pr.source.branch.name.as_str(),
        destination: pr.destination.branch.name.as_str(),
    }
}

/// The output of `pr get`. The keys are listed in the help of the command from
/// `output_keys::PR_GET`, and a test compares the two.
#[derive(Serialize)]
pub(super) struct PrView<'a> {
    id: i64,
    title: &'a str,
    state: &'a str,
    author: &'a str,
    source: &'a str,
    destination: &'a str,
    description: &'a str,
    created: &'a str,
    updated: &'a str,
    comments: String,
    tasks: String,
    /// Kept for the table, which cannot show a nested list.
    approvals: String,
    /// Every participant who approved the pull request, whatever their role.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    approvers: Vec<ApproverRow<'a>>,
    /// Who the reviewers are and where each stands.
    ///
    /// The count above answered "how many approved" and nothing else: not
    /// who they were, not their UUIDs, not whether anyone had requested
    /// changes. Reading any of that meant leaving the CLI entirely. The
    /// table shows them as a second table below the fields; only markdown,
    /// which would flatten them into one cell, leaves them out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reviewers: Vec<ReviewerRow<'a>>,
}

/// `participants` is the list of the pull request, passed in so the rows can
/// borrow from it.
pub(super) fn pr_view<'a>(
    pr: &'a PullRequest,
    participants: &'a [Participant],
    format: OutputFormat,
) -> PrView<'a> {
    let approvals = participants.iter().filter(|part| part.approved).count();
    let approvers = match format {
        OutputFormat::Markdown => Vec::new(),
        _ => approver_rows(participants),
    };
    let reviewers = match format {
        OutputFormat::Markdown => Vec::new(),
        _ => reviewer_rows(participants, false),
    };
    PrView {
        id: pr.id,
        title: pr.title.as_str(),
        state: pr.state.as_str(),
        author: pr.author.display_name.as_str(),
        source: pr.source.branch.name.as_str(),
        destination: pr.destination.branch.name.as_str(),
        description: pr.description.as_deref().unwrap_or(""),
        created: pr.created_on.as_deref().unwrap_or(""),
        updated: pr.updated_on.as_deref().unwrap_or(""),
        comments: pr.comment_count.map(|c| c.to_string()).unwrap_or_default(),
        tasks: pr.task_count.map(|t| t.to_string()).unwrap_or_default(),
        approvals: approvals.to_string(),
        approvers,
        reviewers,
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn create_pull_request(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    title: &str,
    source_branch: &str,
    dest_branch: &str,
    description: Option<&str>,
    reviewers: Vec<String>,
    include_default_reviewers: bool,
) -> Result<()> {
    let mut payload = serde_json::json!({
        "title": title,
        "source": {
            "branch": {
                "name": source_branch
            }
        },
        "destination": {
            "branch": {
                "name": dest_branch
            }
        }
    });

    if let Some(desc) = description {
        payload["description"] = serde_json::json!(desc);
    }

    // Atlassian apply default reviewers in the web UI only; a PR created through
    // the API gets none. Where a merge check requires a default-reviewer
    // approval, that makes every API-created PR unmergeable until someone adds
    // them by hand. Opt-in rather than automatic, so an existing scripted
    // `pr create` does not silently start notifying people.
    let defaults = if include_default_reviewers {
        fetch_default_reviewers(ctx, workspace, repo_slug).await?
    } else {
        Vec::new()
    };

    let merged = merge_reviewer_uuids(&defaults, &reviewers);
    if !merged.is_empty() {
        let reviewer_objs: Vec<_> = merged
            .iter()
            .map(|uuid| serde_json::json!({ "uuid": uuid }))
            .collect();
        payload["reviewers"] = serde_json::json!(reviewer_objs);
    }

    let path = format!(
        "/2.0/repositories/{}/{}/pullrequests",
        encode_path_segment(workspace)?,
        encode_path_segment(repo_slug)?
    );
    let pr: PullRequest = ctx
        .client
        .post(&path, &payload)
        .await
        .with_context(|| format!("Failed to create pull request in {workspace}/{repo_slug}"))?;

    tracing::info!(
        pr_id = pr.id,
        workspace,
        repo_slug,
        "Pull request created successfully"
    );

    #[derive(Serialize)]
    struct Created {
        id: i64,
        title: String,
        source: String,
        destination: String,
        state: String,
    }

    let created = Created {
        id: pr.id,
        title: pr.title.clone(),
        source: pr.source.branch.name.clone(),
        destination: pr.destination.branch.name.clone(),
        state: pr.state.clone(),
    };

    ctx.renderer.render(&created)
}

/// What a pull request edit changes. `None` keeps the current value.
struct PrChanges<'a> {
    title: Option<&'a str>,
    description: Option<&'a str>,
    /// The complete reviewer set to send, as `{uuid}` strings.
    reviewers: Option<Vec<String>>,
}

/// The PUT body for a pull request edit.
///
/// Bitbucket edits a pull request with a PUT of the pull request itself, so a
/// field left out risks being reset. Title, description and reviewers are
/// therefore always sent, each taken from `changes` or else from `current`:
/// `pr update --title` no longer risks the reviewers, and `pr reviewers --add`
/// no longer sends the title alone and drops the description.
///
/// Reviewers the API reported without a UUID cannot be resent. Rather than
/// drop them silently, the field is left out when nothing changes it, and an
/// edit that has to rebuild the list refuses.
fn build_pr_put_body(current: &PullRequest, changes: &PrChanges<'_>) -> serde_json::Value {
    let mut body = serde_json::json!({
        "title": changes.title.unwrap_or(&current.title),
    });
    if let Some(description) = changes.description.or(current.description.as_deref()) {
        body["description"] = serde_json::json!(description);
    }

    let reviewers = match &changes.reviewers {
        Some(requested) => Some(requested.clone()),
        None => match &current.reviewers {
            Some(list) if list.iter().all(|u| u.uuid.is_some()) => {
                Some(list.iter().filter_map(|u| u.uuid.clone()).collect())
            }
            // Present but not resendable, or absent: leave the field out.
            _ => None,
        },
    };
    if let Some(uuids) = reviewers {
        body["reviewers"] = serde_json::json!(uuids
            .iter()
            .map(|uuid| serde_json::json!({ "uuid": uuid }))
            .collect::<Vec<_>>());
    }
    body
}

/// The UUIDs of the current reviewers, for an edit that rebuilds the list.
fn current_reviewer_uuids(pr: &PullRequest) -> Result<Vec<String>> {
    let Some(list) = &pr.reviewers else {
        return Ok(Vec::new());
    };
    list.iter()
        .map(|user| {
            user.uuid.clone().ok_or_else(|| {
                anyhow::anyhow!(
                    "Reviewer '{}' has no UUID in the API response, so the reviewer list cannot \
                     be rewritten without dropping them.",
                    user.display_name
                )
            })
        })
        .collect()
}

/// A reviewer typed on the command line, as the `{uuid}` Bitbucket expects.
///
/// Only UUIDs, braced or bare. Anything else used to be wrapped in braces and
/// sent, so `--add jane` became `{jane}` and came back as an opaque 400.
fn parse_reviewer_uuid(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    let bare = trimmed
        .strip_prefix('{')
        .and_then(|v| v.strip_suffix('}'))
        .unwrap_or(trimmed);
    let groups: Vec<&str> = bare.split('-').collect();
    let is_uuid = groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, len)| g.len() == len && g.chars().all(|c| c.is_ascii_hexdigit()));
    if !is_uuid {
        anyhow::bail!(
            "'{trimmed}' is not a Bitbucket account UUID. Reviewers are named by UUID: \
             `bb pr reviewers <repo> <id>` lists a pull request's, and \
             `bb permission list <repo>` lists the repository's members."
        );
    }
    Ok(format!("{{{bare}}}"))
}

/// Parse the requested reviewers, dropping empty entries and duplicates, and
/// refuse the pull request's author, whom Bitbucket does not accept as a
/// reviewer of their own pull request.
fn requested_reviewers(raw: &[String], author_uuid: Option<&str>) -> Result<Vec<String>> {
    let mut uuids: Vec<String> = Vec::new();
    for value in raw.iter().filter(|v| !v.trim().is_empty()) {
        let uuid = parse_reviewer_uuid(value)?;
        if author_uuid.is_some_and(|author| author.eq_ignore_ascii_case(&uuid)) {
            anyhow::bail!("{uuid} is the pull request's author, who cannot also be a reviewer.");
        }
        if !uuids.iter().any(|u| u.eq_ignore_ascii_case(&uuid)) {
            uuids.push(uuid);
        }
    }
    Ok(uuids)
}

#[allow(clippy::too_many_arguments)]
pub async fn update_pull_request(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    pr_id: i64,
    title: Option<&str>,
    description: Option<&str>,
    reviewers: Option<Vec<String>>,
) -> Result<()> {
    if title.is_none() && description.is_none() && reviewers.is_none() {
        anyhow::bail!("Nothing to update: pass --title, --description or --reviewers.");
    }

    let path = format!(
        "/2.0/repositories/{}/{}/pullrequests/{pr_id}",
        encode_path_segment(workspace)?,
        encode_path_segment(repo_slug)?
    );
    let current: PullRequest = ctx.client.get(&path).await.with_context(|| {
        format!("Failed to fetch pull request {pr_id} from {workspace}/{repo_slug}")
    })?;

    let reviewers = reviewers
        .map(|raw| requested_reviewers(&raw, current.author.uuid.as_deref()))
        .transpose()?;
    let body = build_pr_put_body(
        &current,
        &PrChanges {
            title,
            description,
            reviewers,
        },
    );
    tracing::debug!(
        pr_id,
        workspace,
        repo_slug,
        title_changed = title.is_some(),
        description_changed = description.is_some(),
        reviewers_sent = body
            .get("reviewers")
            .and_then(|r| r.as_array())
            .map(Vec::len),
        "Updating pull request"
    );

    let pr: PullRequest = ctx.client.put(&path, &body).await.with_context(|| {
        format!("Failed to update pull request {pr_id} in {workspace}/{repo_slug}")
    })?;

    tracing::info!(
        pr_id = pr.id,
        workspace,
        repo_slug,
        "Pull request updated successfully"
    );

    #[derive(Serialize)]
    struct Updated {
        id: i64,
        title: String,
        description: String,
        state: String,
        reviewers: Vec<String>,
    }

    let updated = Updated {
        id: pr.id,
        title: pr.title.clone(),
        description: pr.description.clone().unwrap_or_default(),
        state: pr.state.clone(),
        reviewers: pr
            .reviewers
            .as_ref()
            .map(|list| list.iter().map(|u| u.display_name.clone()).collect())
            .unwrap_or_default(),
    };

    ctx.renderer.render(&updated)
}

pub async fn merge_pull_request(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    pr_id: i64,
    merge_strategy: Option<&str>,
    message: Option<&str>,
) -> Result<()> {
    let mut payload = serde_json::json!({});

    if let Some(strategy) = merge_strategy {
        payload["merge_strategy"] = serde_json::json!(strategy);
    }

    if let Some(msg) = message {
        payload["message"] = serde_json::json!(msg);
    }

    let path = format!(
        "/2.0/repositories/{}/{}/pullrequests/{pr_id}/merge",
        encode_path_segment(workspace)?,
        encode_path_segment(repo_slug)?
    );
    let pr: PullRequest = ctx.client.post(&path, &payload).await.with_context(|| {
        format!("Failed to merge pull request {pr_id} in {workspace}/{repo_slug}")
    })?;

    tracing::info!(
        pr_id = pr.id,
        workspace,
        repo_slug,
        "Pull request merged successfully"
    );

    #[derive(Serialize)]
    struct Merged {
        id: i64,
        title: String,
        state: String,
        source: String,
        destination: String,
    }

    let merged = Merged {
        id: pr.id,
        title: pr.title.clone(),
        state: pr.state.clone(),
        source: pr.source.branch.name.clone(),
        destination: pr.destination.branch.name.clone(),
    };

    ctx.renderer.render(&merged)
}

pub async fn decline_pull_request(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    pr_id: i64,
) -> Result<()> {
    let path = format!(
        "/2.0/repositories/{}/{}/pullrequests/{pr_id}/decline",
        encode_path_segment(workspace)?,
        encode_path_segment(repo_slug)?
    );
    let pr: PullRequest = ctx
        .client
        .post(&path, &serde_json::json!({}))
        .await
        .with_context(|| {
            format!("Failed to decline pull request {pr_id} in {workspace}/{repo_slug}")
        })?;

    tracing::info!(
        pr_id = pr.id,
        workspace,
        repo_slug,
        "Pull request declined successfully"
    );

    render_success(
        ctx.renderer,
        &format!("✅ Pull request #{pr_id} declined: {}", pr.title),
        &MutationResult::with_id(format!("Pull request #{pr_id} declined"), pr_id.to_string()),
    )
}

pub async fn approve_pull_request(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    pr_id: i64,
) -> Result<()> {
    #[derive(Deserialize)]
    struct Approval {
        #[allow(dead_code)]
        #[serde(default)]
        approved: bool,
        #[allow(dead_code)]
        user: User,
    }

    let path = format!(
        "/2.0/repositories/{}/{}/pullrequests/{pr_id}/approve",
        encode_path_segment(workspace)?,
        encode_path_segment(repo_slug)?
    );
    let approval: Approval = ctx
        .client
        .post(&path, &serde_json::json!({}))
        .await
        .with_context(|| {
            format!("Failed to approve pull request {pr_id} in {workspace}/{repo_slug}")
        })?;

    tracing::info!(
        pr_id,
        workspace,
        repo_slug,
        "Pull request approved successfully"
    );

    println!(
        "✅ Pull request #{pr_id} approved by {}",
        approval.user.display_name
    );
    Ok(())
}

pub async fn unapprove_pull_request(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    pr_id: i64,
) -> Result<()> {
    let path = format!(
        "/2.0/repositories/{}/{}/pullrequests/{pr_id}/approve",
        encode_path_segment(workspace)?,
        encode_path_segment(repo_slug)?
    );
    let _: serde_json::Value = ctx.client.delete(&path).await.with_context(|| {
        format!("Failed to unapprove pull request {pr_id} in {workspace}/{repo_slug}")
    })?;

    tracing::info!(
        pr_id,
        workspace,
        repo_slug,
        "Pull request approval removed successfully"
    );

    render_success(
        ctx.renderer,
        &format!("✅ Approval removed from pull request #{pr_id}"),
        &MutationResult::with_id(
            format!("Approval removed from pull request #{pr_id}"),
            pr_id.to_string(),
        ),
    )
}

pub async fn list_pr_comments(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    pr_id: i64,
    unresolved_only: bool,
) -> Result<()> {
    // Was a single unpaginated GET, and Bitbucket serves 20 comments per page by
    // default, so any busier pull request was silently cut short.
    let path = format!(
        "/2.0/repositories/{workspace}/{repo_slug}/pullrequests/{pr_id}/comments?pagelen=100"
    );
    let (comments, comments_page) =
        fetch_paged::<BitbucketPage<Comment>>(&ctx.client, &path, PageLimits::new(None))
            .await
            .with_context(|| {
                format!(
                    "Failed to list comments for pull request {pr_id} in {workspace}/{repo_slug}"
                )
            })?;

    if comments_page.truncated {
        eprintln!(
            "warning: showing {} comments for pull request {pr_id}; the thread is longer.",
            comments.len()
        );
    }

    let rows = comment_rows(&comments, unresolved_only);
    let empty_message = if unresolved_only {
        "No unresolved comments found"
    } else {
        "No comments found"
    };

    if rows.is_empty() {
        tracing::info!(
            pr_id,
            workspace,
            repo_slug,
            unresolved_only,
            "{empty_message}"
        );
    }

    ctx.renderer.render_list_or_empty(&rows, empty_message)
}

#[allow(clippy::too_many_arguments)]
pub async fn add_pr_comment(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    pr_id: i64,
    content: &str,
    parent: Option<i64>,
    inline_path: Option<&str>,
    inline_line: Option<u32>,
    side: Side,
) -> Result<()> {
    let payload = comment_payload(content, parent, inline_path, inline_line, side);

    let path = format!(
        "/2.0/repositories/{}/{}/pullrequests/{pr_id}/comments",
        encode_path_segment(workspace)?,
        encode_path_segment(repo_slug)?
    );
    let comment: Comment = ctx.client.post(&path, &payload).await.with_context(|| {
        format!("Failed to add comment to pull request {pr_id} in {workspace}/{repo_slug}")
    })?;

    let is_inline = inline_path.is_some();
    tracing::info!(
        comment_id = comment.id,
        pr_id,
        is_inline,
        "Comment added successfully"
    );

    let kind = if is_inline {
        "Inline comment"
    } else {
        "Comment"
    };
    let message = format!("{kind} added to pull request #{pr_id}");
    render_success(
        ctx.renderer,
        &format!("✅ {message}"),
        &MutationResult::with_id(message.clone(), pr_id.to_string()),
    )
}

pub async fn resolve_pr_comment(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    pr_id: i64,
    comment_id: i64,
) -> Result<()> {
    let path = format!(
        "/2.0/repositories/{}/{}/pullrequests/{pr_id}/comments/{comment_id}/resolve",
        encode_path_segment(workspace)?,
        encode_path_segment(repo_slug)?
    );
    let _: serde_json::Value = ctx
        .client
        .post(&path, &serde_json::json!({}))
        .await
        .with_context(|| {
            format!(
                "Failed to resolve comment {comment_id} on pull request {pr_id} in {workspace}/{repo_slug}"
            )
        })?;

    tracing::info!(comment_id, pr_id, "Comment thread resolved successfully");
    render_success(
        ctx.renderer,
        &format!("✅ Comment {comment_id} resolved on pull request #{pr_id}"),
        &MutationResult::with_id(
            format!("Comment {comment_id} resolved on pull request #{pr_id}"),
            comment_id.to_string(),
        ),
    )
}

pub async fn reopen_pr_comment(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    pr_id: i64,
    comment_id: i64,
) -> Result<()> {
    let path = format!(
        "/2.0/repositories/{}/{}/pullrequests/{pr_id}/comments/{comment_id}/resolve",
        encode_path_segment(workspace)?,
        encode_path_segment(repo_slug)?
    );
    ctx.client
        .delete_no_content(&path)
        .await
        .with_context(|| {
            format!(
                "Failed to reopen comment {comment_id} on pull request {pr_id} in {workspace}/{repo_slug}"
            )
        })?;

    tracing::info!(comment_id, pr_id, "Comment thread reopened successfully");
    render_success(
        ctx.renderer,
        &format!("✅ Comment {comment_id} reopened on pull request #{pr_id}"),
        &MutationResult::with_id(
            format!("Comment {comment_id} reopened on pull request #{pr_id}"),
            comment_id.to_string(),
        ),
    )
}

/// Normalise a Bitbucket account UUID to the brace form the API expects (`{uuid}`),
/// so `--add abc-123` and `--add '{abc-123}'` both work.
fn normalize_uuid(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        trimmed.to_string()
    } else {
        format!("{{{trimmed}}}")
    }
}

/// Merge the PR's existing reviewer UUIDs with the requested ones, preserving order and
/// dropping duplicates and empties.
fn merge_reviewer_uuids(existing: &[String], requested: &[String]) -> Vec<String> {
    let mut merged: Vec<String> = Vec::new();
    for uuid in existing.iter().chain(requested.iter()) {
        let normalized = normalize_uuid(uuid);
        if normalized == "{}" || merged.contains(&normalized) {
            continue;
        }
        merged.push(normalized);
    }
    merged
}

/// The repository's effective default reviewers.
///
/// `effective-default-reviewers`, not `default-reviewers`: the plain form
/// returns only the repository's own list, while the effective one merges in
/// those configured at project level and tags each with `reviewer_type`. Using
/// the plain form would silently omit every project-level reviewer, which on a
/// workspace that configures them centrally means omitting all of them.
async fn fetch_default_reviewers(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
) -> Result<Vec<String>> {
    #[derive(Deserialize)]
    struct DefaultReviewer {
        #[serde(default)]
        user: Option<User>,
        #[serde(default)]
        uuid: Option<String>,
    }

    let path = format!(
        "/2.0/repositories/{workspace}/{repo_slug}/effective-default-reviewers?pagelen=100"
    );
    let (entries, _) =
        fetch_paged::<BitbucketPage<DefaultReviewer>>(&ctx.client, &path, PageLimits::new(None))
            .await
            .with_context(|| {
                format!("Failed to fetch default reviewers for {workspace}/{repo_slug}")
            })?;

    // The payload nests the account under `user`; older shapes put the uuid at
    // the top level. Accept either rather than silently returning nothing.
    Ok(entries
        .into_iter()
        .filter_map(|entry| entry.user.and_then(|u| u.uuid).or(entry.uuid))
        .collect())
}

/// Add reviewers to a pull request.
///
/// Bitbucket Cloud has no endpoint for adding a single reviewer to an existing PR: the
/// reviewer list is replaced wholesale by a `PUT` on the pull request itself. So we read the
/// current reviewers, union the requested UUIDs in, and PUT the result back.
pub async fn add_pr_reviewers(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    pr_id: i64,
    reviewers: Vec<String>,
) -> Result<()> {
    let path = format!(
        "/2.0/repositories/{}/{}/pullrequests/{pr_id}",
        encode_path_segment(workspace)?,
        encode_path_segment(repo_slug)?
    );
    let pr: PullRequest = ctx.client.get(&path).await.with_context(|| {
        format!("Failed to fetch pull request {pr_id} from {workspace}/{repo_slug}")
    })?;

    let existing = current_reviewer_uuids(&pr)?;
    let requested = requested_reviewers(&reviewers, pr.author.uuid.as_deref())?;
    let merged = merge_reviewer_uuids(&existing, &requested);
    tracing::info!(
        pr_id,
        workspace,
        repo_slug,
        existing = existing.len(),
        requested = reviewers.len(),
        total = merged.len(),
        "Updating pull request reviewers"
    );

    let payload = build_pr_put_body(
        &pr,
        &PrChanges {
            title: None,
            description: None,
            reviewers: Some(merged.clone()),
        },
    );

    let _: serde_json::Value = ctx
        .client
        .put(&path, &payload)
        .await
        .with_context(|| format!("Failed to add reviewers to pull request {pr_id}"))?;

    tracing::info!(pr_id, count = merged.len(), "Reviewers added successfully");

    render_success(
        ctx.renderer,
        &format!("✅ Reviewers added to pull request #{pr_id}"),
        &MutationResult::with_id(
            format!("Reviewers added to pull request #{pr_id}"),
            pr_id.to_string(),
        ),
    )
}

/// List reviewers (or all participants) on a pull request along with their review status.
pub async fn list_pr_reviewers(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    pr_id: i64,
    show_all: bool,
) -> Result<()> {
    let path = format!("/2.0/repositories/{workspace}/{repo_slug}/pullrequests/{pr_id}");
    let pr: PullRequest = ctx.client.get(&path).await.with_context(|| {
        format!("Failed to fetch pull request {pr_id} from {workspace}/{repo_slug}")
    })?;

    let participants = pr.participants.unwrap_or_default();
    let rows = reviewer_rows(&participants, show_all);

    if rows.is_empty() {
        tracing::info!(pr_id, workspace, repo_slug, show_all, "No reviewers found");
    }

    ctx.renderer
        .render_list_or_empty(&rows, "No reviewers found")
}

pub async fn get_pr_diff(
    _ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    pr_id: i64,
) -> Result<()> {
    tracing::info!(
        pr_id,
        workspace,
        repo_slug,
        "Fetching diff for pull request"
    );

    println!("Diff for pull request #{pr_id}:");
    println!("View at: https://bitbucket.org/{workspace}/{repo_slug}/pull-requests/{pr_id}/diff");
    println!("\nNote: Use the web interface to view the full diff with syntax highlighting");

    Ok(())
}

/// Get pull request information for pipeline operations
/// Returns source branch, workspace, repo, and PR state
pub async fn get_pr_info(
    ctx: &BitbucketContext<'_>,
    workspace: &str,
    repo_slug: &str,
    pr_id: i64,
) -> Result<PullRequestInfo> {
    let path = format!("/2.0/repositories/{workspace}/{repo_slug}/pullrequests/{pr_id}");
    let pr: PullRequest = ctx
        .client
        .get(&path)
        .await
        .with_context(|| format!("Failed to fetch PR #{pr_id} from {workspace}/{repo_slug}"))?;

    let source_branch = pr.source.branch.name;

    // Extract source workspace and repo from the source repository
    let (source_workspace, source_repo) = if let Some(ref repo) = pr.source.repository {
        let ws = repo
            .workspace
            .as_ref()
            .map(|w| w.slug.clone())
            .unwrap_or_else(|| workspace.to_string());
        let repo_name = repo.name.clone();
        (ws, repo_name)
    } else {
        // If no source repository info, assume same workspace/repo (not a fork)
        (workspace.to_string(), repo_slug.to_string())
    };

    Ok(PullRequestInfo {
        source_branch,
        source_workspace,
        source_repo,
        state: pr.state,
    })
}

/// Check if a PR is from a fork
pub fn is_from_fork(pr_info: &PullRequestInfo, target_workspace: &str, target_repo: &str) -> bool {
    pr_info.source_workspace != target_workspace || pr_info.source_repo != target_repo
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlassian_cli_api::ApiClient;
    use atlassian_cli_output::{OutputFormat, OutputRenderer};
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const AUTHOR: &str = "{aaaaaaaa-0000-0000-0000-000000000001}";
    const REVIEWER_A: &str = "{bbbbbbbb-0000-0000-0000-000000000002}";
    const REVIEWER_B: &str = "{cccccccc-0000-0000-0000-000000000003}";
    const PR_PATH: &str = "/2.0/repositories/ws/web_app/pullrequests/54";

    fn pr_json(reviewers: &[&str]) -> serde_json::Value {
        serde_json::json!({
            "id": 54,
            "title": "Add image resizing",
            "description": "Resizes uploads before storage.",
            "state": "OPEN",
            "author": {"display_name": "Author", "uuid": AUTHOR},
            "source": {"branch": {"name": "feature/resize"}},
            "destination": {"branch": {"name": "main"}},
            "reviewers": reviewers
                .iter()
                .map(|u| serde_json::json!({"display_name": "Someone", "uuid": u}))
                .collect::<Vec<_>>()
        })
    }

    fn pr(reviewers: &[&str]) -> PullRequest {
        serde_json::from_value(pr_json(reviewers)).unwrap()
    }

    /// GET the pull request, and expect exactly one PUT with `expected` as its body.
    async fn server_expecting_put(
        current: serde_json::Value,
        expected: serde_json::Value,
    ) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(PR_PATH))
            .respond_with(ResponseTemplate::new(200).set_body_json(current.clone()))
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .and(path(PR_PATH))
            .and(body_json(expected))
            .respond_with(ResponseTemplate::new(200).set_body_json(current))
            .expect(1)
            .mount(&server)
            .await;
        server
    }

    fn json_ctx<'a>(server: &MockServer, renderer: &'a OutputRenderer) -> BitbucketContext<'a> {
        BitbucketContext {
            client: ApiClient::new(server.uri()).unwrap(),
            renderer,
            is_bearer: false,
        }
    }

    #[test]
    fn a_title_edit_resends_the_description_and_reviewers() {
        let body = build_pr_put_body(
            &pr(&[REVIEWER_A]),
            &PrChanges {
                title: Some("Resize images"),
                description: None,
                reviewers: None,
            },
        );
        assert_eq!(
            body,
            serde_json::json!({
                "title": "Resize images",
                "description": "Resizes uploads before storage.",
                "reviewers": [{"uuid": REVIEWER_A}]
            })
        );
    }

    /// A reviewer the API reported without a UUID cannot be resent. Leaving
    /// the field out keeps them; sending a partial list would remove them.
    #[test]
    fn reviewers_without_uuids_are_left_alone_rather_than_dropped() {
        let mut current = pr(&[]);
        current.reviewers = Some(vec![User {
            display_name: "No Uuid".to_string(),
            uuid: None,
        }]);
        let changes = PrChanges {
            title: Some("x"),
            description: None,
            reviewers: None,
        };
        assert!(build_pr_put_body(&current, &changes)
            .get("reviewers")
            .is_none());
        assert!(current_reviewer_uuids(&current).is_err());
    }

    #[test]
    fn reviewers_must_be_account_uuids() {
        assert_eq!(
            parse_reviewer_uuid("bbbbbbbb-0000-0000-0000-000000000002").unwrap(),
            REVIEWER_A
        );
        assert_eq!(parse_reviewer_uuid(REVIEWER_A).unwrap(), REVIEWER_A);
        let err = parse_reviewer_uuid("jane").unwrap_err().to_string();
        assert!(err.contains("bb pr reviewers"), "{err}");
        assert!(parse_reviewer_uuid("{abc-123}").is_err());
    }

    #[test]
    fn the_author_cannot_be_requested_as_a_reviewer() {
        let err = requested_reviewers(&[AUTHOR.to_string()], Some(AUTHOR))
            .unwrap_err()
            .to_string();
        assert!(err.contains("author"), "{err}");
    }

    #[test]
    fn requested_reviewers_drop_blanks_and_duplicates() {
        let raw = vec![
            REVIEWER_A.to_string(),
            " ".to_string(),
            REVIEWER_A
                .trim_matches(|c| c == '{' || c == '}')
                .to_string(),
            REVIEWER_B.to_string(),
        ];
        assert_eq!(
            requested_reviewers(&raw, Some(AUTHOR)).unwrap(),
            vec![REVIEWER_A.to_string(), REVIEWER_B.to_string()]
        );
        assert!(requested_reviewers(&[String::new()], None)
            .unwrap()
            .is_empty());
    }

    /// Item 12: `pr update --reviewers` replaces the set, keeping title and description.
    #[tokio::test]
    async fn update_reviewers_replaces_the_set_and_keeps_the_rest() {
        let server = server_expecting_put(
            pr_json(&[REVIEWER_A]),
            serde_json::json!({
                "title": "Add image resizing",
                "description": "Resizes uploads before storage.",
                "reviewers": [{"uuid": REVIEWER_B}]
            }),
        )
        .await;
        let renderer = OutputRenderer::new(OutputFormat::Json);
        update_pull_request(
            &json_ctx(&server, &renderer),
            "ws",
            "web_app",
            54,
            None,
            None,
            Some(vec![REVIEWER_B.to_string()]),
        )
        .await
        .unwrap();
    }

    /// A title edit used to PUT `{title}` alone.
    #[tokio::test]
    async fn update_title_resends_description_and_reviewers() {
        let server = server_expecting_put(
            pr_json(&[REVIEWER_A]),
            serde_json::json!({
                "title": "Resize images",
                "description": "Resizes uploads before storage.",
                "reviewers": [{"uuid": REVIEWER_A}]
            }),
        )
        .await;
        let renderer = OutputRenderer::new(OutputFormat::Json);
        update_pull_request(
            &json_ctx(&server, &renderer),
            "ws",
            "web_app",
            54,
            Some("Resize images"),
            None,
            None,
        )
        .await
        .unwrap();
    }

    /// `--add` used to PUT `{title, reviewers}` and drop the description.
    #[tokio::test]
    async fn add_reviewers_keeps_the_description() {
        let server = server_expecting_put(
            pr_json(&[REVIEWER_A]),
            serde_json::json!({
                "title": "Add image resizing",
                "description": "Resizes uploads before storage.",
                "reviewers": [{"uuid": REVIEWER_A}, {"uuid": REVIEWER_B}]
            }),
        )
        .await;
        let renderer = OutputRenderer::new(OutputFormat::Json);
        add_pr_reviewers(
            &json_ctx(&server, &renderer),
            "ws",
            "web_app",
            54,
            vec![REVIEWER_B.to_string()],
        )
        .await
        .unwrap();
    }

    /// A name where a UUID belongs fails before anything is written.
    #[tokio::test]
    async fn a_bad_reviewer_value_sends_no_put() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(PR_PATH))
            .respond_with(ResponseTemplate::new(200).set_body_json(pr_json(&[])))
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .respond_with(ResponseTemplate::new(200))
            .expect(0)
            .mount(&server)
            .await;
        let renderer = OutputRenderer::new(OutputFormat::Json);
        let err = update_pull_request(
            &json_ctx(&server, &renderer),
            "ws",
            "web_app",
            54,
            None,
            None,
            Some(vec!["jane".to_string()]),
        )
        .await
        .unwrap_err();
        assert!(
            err.to_string().contains("not a Bitbucket account UUID"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn an_update_with_nothing_to_change_is_refused() {
        let server = MockServer::start().await;
        let renderer = OutputRenderer::new(OutputFormat::Json);
        let err = update_pull_request(
            &json_ctx(&server, &renderer),
            "ws",
            "web_app",
            54,
            None,
            None,
            None,
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("Nothing to update"), "{err}");
    }

    #[test]
    fn test_participant_status_approved_state() {
        assert_eq!(participant_status(true, Some("approved")), "Approved");
    }

    #[test]
    fn test_participant_status_changes_requested() {
        assert_eq!(
            participant_status(false, Some("changes_requested")),
            "Changes Requested"
        );
    }

    #[test]
    fn test_participant_status_no_state_but_approved_fallback() {
        // Older API responses may omit `state` but still set `approved`.
        assert_eq!(participant_status(true, None), "Approved");
    }

    #[test]
    fn test_participant_status_no_response() {
        assert_eq!(participant_status(false, None), "No Response");
    }

    fn participant(
        name: &str,
        role: &str,
        approved: bool,
        state: Option<&str>,
        participated_on: Option<&str>,
    ) -> Participant {
        Participant {
            approved,
            user: User {
                display_name: name.to_string(),
                uuid: None,
            },
            role: role.to_string(),
            state: state.map(str::to_string),
            participated_on: participated_on.map(str::to_string),
        }
    }

    fn sample_participants() -> Vec<Participant> {
        vec![
            participant(
                "Jane Doe",
                "REVIEWER",
                true,
                Some("approved"),
                Some("2026-08-10T12:00:00Z"),
            ),
            participant(
                "John Smith",
                "REVIEWER",
                false,
                Some("changes_requested"),
                Some("2026-08-11T09:30:00Z"),
            ),
            participant("Alex Lee", "REVIEWER", false, None, None),
            participant(
                "Sam Chen",
                "PARTICIPANT",
                false,
                None,
                Some("2026-08-12T08:00:00Z"),
            ),
        ]
    }

    #[test]
    fn test_reviewer_rows_default_excludes_participants() {
        let participants = sample_participants();
        let rows = reviewer_rows(&participants, false);

        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|r| r.role == "REVIEWER"));
        assert_eq!(rows[0].name, "Jane Doe");
        assert_eq!(rows[0].status, "Approved");
        assert_eq!(rows[0].participated_on, "2026-08-10T12:00:00Z");
        assert_eq!(rows[1].status, "Changes Requested");
        assert_eq!(rows[2].status, "No Response");
        // Missing participated_on renders as an empty cell, not "null".
        assert_eq!(rows[2].participated_on, "");
    }

    #[test]
    fn test_reviewer_rows_all_includes_participants() {
        let participants = sample_participants();
        let rows = reviewer_rows(&participants, true);

        assert_eq!(rows.len(), 4);
        assert_eq!(rows[3].name, "Sam Chen");
        assert_eq!(rows[3].role, "PARTICIPANT");
        assert_eq!(rows[3].status, "No Response");
    }

    #[test]
    fn test_reviewer_rows_empty() {
        assert!(reviewer_rows(&[], false).is_empty());
        assert!(reviewer_rows(&[], true).is_empty());
    }

    #[test]
    fn test_reviewer_rows_no_reviewers_only_participants() {
        let participants = vec![participant("Sam Chen", "PARTICIPANT", false, None, None)];

        assert!(reviewer_rows(&participants, false).is_empty());
        assert_eq!(reviewer_rows(&participants, true).len(), 1);
    }

    #[test]
    fn test_approver_rows_includes_approved_reviewers_and_participants() {
        let mut participants = sample_participants();
        participants.push(participant(
            "Pat Taylor",
            "PARTICIPANT",
            true,
            Some("approved"),
            Some("2025-01-03T09:00:00Z"),
        ));
        let rows = approver_rows(&participants);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "Jane Doe");
        assert_eq!(rows[0].role, "REVIEWER");
        assert_eq!(rows[0].participated_on, "2026-08-10T12:00:00Z");
        assert_eq!(rows[1].name, "Pat Taylor");
        assert_eq!(rows[1].role, "PARTICIPANT");
        assert_eq!(rows[1].participated_on, "2025-01-03T09:00:00Z");
    }

    #[test]
    fn test_approver_rows_empty_when_no_approvals() {
        let participants = vec![
            participant("Alex Lee", "REVIEWER", false, None, None),
            participant(
                "John Smith",
                "REVIEWER",
                false,
                Some("changes_requested"),
                Some("2025-01-02T12:00:00Z"),
            ),
        ];
        assert!(approver_rows(&participants).is_empty());
    }

    #[test]
    fn test_approver_rows_defaults_missing_uuid_and_participated_on() {
        let participants = vec![Participant {
            approved: true,
            user: User {
                display_name: "Casey Kim".to_string(),
                uuid: None,
            },
            role: "PARTICIPANT".to_string(),
            state: None,
            participated_on: None,
        }];
        let rows = approver_rows(&participants);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "Casey Kim");
        assert_eq!(rows[0].uuid, "");
        assert_eq!(rows[0].role, "PARTICIPANT");
        assert_eq!(rows[0].participated_on, "");
    }

    #[test]
    fn test_pr_view_approvers_matches_approvals_and_omits_in_markdown() {
        let participants = vec![
            participant(
                "Jane Doe",
                "REVIEWER",
                true,
                Some("approved"),
                Some("2025-01-01T10:00:00Z"),
            ),
            participant(
                "Pat Taylor",
                "PARTICIPANT",
                true,
                Some("approved"),
                Some("2025-01-03T09:00:00Z"),
            ),
        ];
        let pr: PullRequest = serde_json::from_value(serde_json::json!({
            "id": 7,
            "title": "Demo",
            "state": "OPEN",
            "author": {"display_name": "Author", "uuid": "{a-1}"},
            "source": {"branch": {"name": "feat"}},
            "destination": {"branch": {"name": "main"}}
        }))
        .unwrap();

        let json_view =
            serde_json::to_value(pr_view(&pr, &participants, OutputFormat::Json)).unwrap();
        assert_eq!(json_view["approvals"], "2");
        assert_eq!(json_view["approvers"].as_array().unwrap().len(), 2);
        assert_eq!(json_view["reviewers"].as_array().unwrap().len(), 1);

        let md_view =
            serde_json::to_value(pr_view(&pr, &participants, OutputFormat::Markdown)).unwrap();
        assert_eq!(md_view["approvals"], "2");
        assert!(md_view.get("approvers").is_none());
    }

    #[test]
    fn test_normalize_uuid_adds_braces() {
        assert_eq!(normalize_uuid("abc-123"), "{abc-123}");
        assert_eq!(normalize_uuid("{abc-123}"), "{abc-123}");
        assert_eq!(normalize_uuid("  abc-123  "), "{abc-123}");
    }

    #[test]
    fn test_merge_reviewer_uuids_unions_and_dedupes() {
        let existing = vec!["{a}".to_string(), "b".to_string()];
        let requested = vec!["b".to_string(), "{c}".to_string(), "a".to_string()];

        assert_eq!(
            merge_reviewer_uuids(&existing, &requested),
            vec!["{a}".to_string(), "{b}".to_string(), "{c}".to_string()]
        );
    }

    #[test]
    fn test_merge_reviewer_uuids_keeps_existing_when_nothing_requested() {
        let existing = vec!["{a}".to_string()];

        assert_eq!(
            merge_reviewer_uuids(&existing, &[]),
            vec!["{a}".to_string()]
        );
    }

    #[test]
    fn test_merge_reviewer_uuids_skips_empty_entries() {
        let requested = vec!["".to_string(), "  ".to_string(), "a".to_string()];

        assert_eq!(
            merge_reviewer_uuids(&[], &requested),
            vec!["{a}".to_string()]
        );
    }

    #[test]
    fn comment_payload_includes_parent_for_threaded_reply() {
        assert_eq!(
            comment_payload("Fixed", Some(843649259), None, None, Side::New),
            serde_json::json!({
                "content": {"raw": "Fixed"},
                "parent": {"id": 843649259}
            })
        );
        assert_eq!(
            comment_payload("Top level", None, None, None, Side::New),
            serde_json::json!({"content": {"raw": "Top level"}})
        );
    }

    #[test]
    fn comment_row_preserves_full_content_and_parent() {
        let mut comment: Comment = serde_json::from_value(serde_json::json!({
            "id": 843649260,
            "content": {"raw": "First line\nIdempotency marker"},
            "user": {"display_name": "OCR"},
            "created_on": "2026-08-18T06:01:54Z",
            "parent": {"id": 843649259}
        }))
        .unwrap();

        let row = serde_json::to_value(comment_row(&comment, false)).unwrap();
        assert_eq!(row["content"], "First line\nIdempotency marker");
        assert_eq!(row["parent"], 843649259);

        comment.parent = None;
        assert!(serde_json::to_value(comment_row(&comment, false)).unwrap()["parent"].is_null());
    }

    fn thread_comment(id: i64, parent: Option<i64>, resolved: bool) -> Comment {
        let mut raw = serde_json::json!({
            "id": id,
            "content": {"raw": format!("comment {id}")},
            "user": {"display_name": "Dana"}
        });
        if let Some(parent) = parent {
            raw["parent"] = serde_json::json!({"id": parent});
        }
        if resolved {
            raw["resolution"] = serde_json::json!({
                "type": "comment_resolution",
                "user": {"display_name": "Dana"},
                "created_on": "2026-11-18T10:00:00Z"
            });
        }
        serde_json::from_value(raw).unwrap()
    }

    fn row_ids(rows: &[CommentRow<'_>]) -> Vec<i64> {
        rows.iter().map(|row| row.id).collect()
    }

    #[test]
    fn comment_rows_report_deleted_and_resolved_state() {
        let comments: Vec<Comment> = serde_json::from_value(serde_json::json!([
            {
                "id": 1,
                "content": {"raw": ""},
                "user": {"display_name": "Dana"},
                "deleted": true
            },
            {
                "id": 2,
                "content": {"raw": "Fixed"},
                "user": {"display_name": "Dana"},
                "deleted": false,
                "resolution": {"type": "comment_resolution"}
            },
            {
                "id": 3,
                "content": {"raw": "No state fields"},
                "user": {"display_name": "Dana"},
                "resolution": null
            }
        ]))
        .unwrap();

        let rows = serde_json::to_value(comment_rows(&comments, false)).unwrap();
        assert_eq!(rows[0]["deleted"], true);
        assert_eq!(rows[0]["resolved"], false);
        assert_eq!(rows[1]["deleted"], false);
        assert_eq!(rows[1]["resolved"], true);
        assert_eq!(rows[2]["deleted"], false);
        assert_eq!(rows[2]["resolved"], false);
    }

    #[test]
    fn replies_inherit_their_thread_resolution() {
        // Bitbucket sets `resolution` on the root only, so 11 and 12 must look
        // it up through their parents.
        let comments = vec![
            thread_comment(10, None, true),
            thread_comment(11, Some(10), false),
            thread_comment(12, Some(11), false),
            thread_comment(20, None, false),
            thread_comment(21, Some(20), false),
        ];

        let resolved: Vec<(i64, bool)> = comment_rows(&comments, false)
            .iter()
            .map(|row| (row.id, row.resolved))
            .collect();
        assert_eq!(
            resolved,
            vec![(10, true), (11, true), (12, true), (20, false), (21, false)]
        );
    }

    #[test]
    fn unresolved_only_drops_whole_resolved_threads() {
        let comments = vec![
            thread_comment(10, None, true),
            thread_comment(11, Some(10), false),
            thread_comment(20, None, false),
            thread_comment(21, Some(20), false),
            thread_comment(30, None, true),
        ];

        assert_eq!(row_ids(&comment_rows(&comments, true)), vec![20, 21]);
        assert_eq!(
            row_ids(&comment_rows(&comments, false)),
            vec![10, 11, 20, 21, 30]
        );
    }

    #[test]
    fn a_reply_whose_parent_is_missing_counts_as_unresolved() {
        let comments = vec![thread_comment(11, Some(10), false)];
        assert_eq!(row_ids(&comment_rows(&comments, true)), vec![11]);
    }

    #[test]
    fn a_parent_cycle_does_not_hang_the_thread_walk() {
        let comments = vec![
            thread_comment(1, Some(2), false),
            thread_comment(2, Some(1), false),
        ];
        assert_eq!(row_ids(&comment_rows(&comments, true)), vec![1, 2]);
    }

    #[tokio::test]
    async fn comment_threads_can_be_resolved_and_reopened() {
        let server = MockServer::start().await;
        let endpoint = "/2.0/repositories/workspace/repo/pullrequests/42/comments/99/resolve";

        Mock::given(method("POST"))
            .and(path(endpoint))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "type": "pullrequest_comment_resolution"
            })))
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path(endpoint))
            .respond_with(ResponseTemplate::new(204))
            .mount(&server)
            .await;

        let renderer = OutputRenderer::new(OutputFormat::Json);
        let ctx = BitbucketContext {
            client: ApiClient::new(server.uri()).unwrap(),
            renderer: &renderer,
            is_bearer: false,
        };

        resolve_pr_comment(&ctx, "workspace", "repo", 42, 99)
            .await
            .unwrap();
        reopen_pr_comment(&ctx, "workspace", "repo", 42, 99)
            .await
            .unwrap();
    }

    #[test]
    fn test_side_display() {
        assert_eq!(Side::New.to_string(), "new");
        assert_eq!(Side::Old.to_string(), "old");
    }

    #[test]
    fn test_build_comment_payload_global() {
        let payload = comment_payload("Looks good!", None, None, None, Side::New);
        assert_eq!(
            payload,
            serde_json::json!({
                "content": { "raw": "Looks good!" }
            })
        );
    }

    #[test]
    fn test_build_comment_payload_inline_new_side_line() {
        let payload = comment_payload(
            "Nit: rename this",
            None,
            Some("src/main.rs"),
            Some(42),
            Side::New,
        );
        assert_eq!(
            payload,
            serde_json::json!({
                "content": { "raw": "Nit: rename this" },
                "inline": { "path": "src/main.rs", "to": 42 }
            })
        );
    }

    #[test]
    fn test_build_comment_payload_inline_old_side_line() {
        let payload = comment_payload(
            "Why remove this?",
            None,
            Some("src/main.rs"),
            Some(17),
            Side::Old,
        );
        assert_eq!(
            payload,
            serde_json::json!({
                "content": { "raw": "Why remove this?" },
                "inline": { "path": "src/main.rs", "from": 17 }
            })
        );
    }

    #[test]
    fn test_build_comment_payload_file_level_inline_no_line() {
        // path but no line -> file-level inline comment; side is irrelevant and must not leak into payload
        let payload = comment_payload(
            "Whole-file comment",
            None,
            Some("README.md"),
            None,
            Side::New,
        );
        assert_eq!(
            payload,
            serde_json::json!({
                "content": { "raw": "Whole-file comment" },
                "inline": { "path": "README.md" }
            })
        );
    }

    #[test]
    fn test_build_comment_payload_file_level_inline_ignores_side_when_no_line() {
        // Regression guard: with no line, `side` must not leak into the payload
        // regardless of whether it's New or Old.
        let new_side = comment_payload(
            "Whole-file comment",
            None,
            Some("README.md"),
            None,
            Side::New,
        );
        let old_side = comment_payload(
            "Whole-file comment",
            None,
            Some("README.md"),
            None,
            Side::Old,
        );
        assert_eq!(new_side, old_side);
        assert_eq!(
            old_side,
            serde_json::json!({
                "content": { "raw": "Whole-file comment" },
                "inline": { "path": "README.md" }
            })
        );
    }

    #[test]
    fn test_side_default_is_new() {
        assert_eq!(Side::default(), Side::New);
    }

    #[test]
    fn test_comment_deserializes_inline_line_new_side() {
        let raw = serde_json::json!({
            "id": 1,
            "content": { "raw": "nit" },
            "user": { "display_name": "Alice" },
            "created_on": "2026-08-20T12:00:00Z",
            "inline": { "path": "src/main.rs", "to": 42, "from": null }
        });
        let c: Comment = serde_json::from_value(raw).unwrap();
        let inline = c.inline.expect("inline present");
        assert_eq!(inline.path, "src/main.rs");
        assert_eq!(inline.to, Some(42));
        assert_eq!(inline.from, None);
    }

    #[test]
    fn test_comment_deserializes_inline_line_old_side() {
        let raw = serde_json::json!({
            "id": 2,
            "content": { "raw": "removed on purpose" },
            "user": { "display_name": "Bob" },
            "inline": { "path": "src/main.rs", "from": 17 }
        });
        let c: Comment = serde_json::from_value(raw).unwrap();
        let inline = c.inline.expect("inline present");
        assert_eq!(inline.from, Some(17));
        assert_eq!(inline.to, None);
    }

    #[test]
    fn test_comment_deserializes_global_comment_without_inline() {
        let raw = serde_json::json!({
            "id": 3,
            "content": { "raw": "LGTM" },
            "user": { "display_name": "Carol" }
        });
        let c: Comment = serde_json::from_value(raw).unwrap();
        assert!(c.inline.is_none());
    }

    #[test]
    fn test_format_comment_location_global_is_empty() {
        assert_eq!(format_comment_location(None), String::new());
    }

    #[test]
    fn test_format_comment_location_inline_new_side_line() {
        let inline = Inline {
            path: "src/main.rs".to_string(),
            to: Some(42),
            from: None,
        };
        assert_eq!(format_comment_location(Some(&inline)), "src/main.rs:42");
    }

    #[test]
    fn test_format_comment_location_inline_old_side_line() {
        let inline = Inline {
            path: "src/main.rs".to_string(),
            to: None,
            from: Some(17),
        };
        assert_eq!(format_comment_location(Some(&inline)), "src/main.rs:17");
    }

    #[test]
    fn test_format_comment_location_inline_file_level_no_line() {
        let inline = Inline {
            path: "README.md".to_string(),
            to: None,
            from: None,
        };
        assert_eq!(format_comment_location(Some(&inline)), "README.md");
    }

    #[test]
    fn test_format_comment_location_prefers_to_when_both_set() {
        // Bitbucket's docs say only one of `to`/`from` should be set for a
        // line-anchored inline comment, but if both ever come back, this pins
        // the deterministic "prefer `to` (destination revision)" tie-break.
        let inline = Inline {
            path: "src/main.rs".to_string(),
            to: Some(10),
            from: Some(20),
        };
        assert_eq!(format_comment_location(Some(&inline)), "src/main.rs:10");
    }

    #[test]
    fn test_format_comment_location_treats_zero_as_no_line() {
        // Bitbucket lines are 1-indexed and we reject `--line 0` on the way
        // out, so a 0 in the response is a sentinel or a serialisation glitch
        // rather than an anchor. Degrade to file-level rather than rendering
        // "src/main.rs:0".
        let inline_to_zero = Inline {
            path: "src/main.rs".to_string(),
            to: Some(0),
            from: None,
        };
        assert_eq!(
            format_comment_location(Some(&inline_to_zero)),
            "src/main.rs"
        );

        let inline_from_zero = Inline {
            path: "src/main.rs".to_string(),
            to: None,
            from: Some(0),
        };
        assert_eq!(
            format_comment_location(Some(&inline_from_zero)),
            "src/main.rs"
        );

        // A real `from` still wins when `to` is 0.
        let inline_to_zero_from_real = Inline {
            path: "src/main.rs".to_string(),
            to: Some(0),
            from: Some(17),
        };
        assert_eq!(
            format_comment_location(Some(&inline_to_zero_from_real)),
            "src/main.rs:17"
        );
    }

    #[test]
    fn test_inline_deserialises_when_path_is_missing() {
        // Defensive: if Bitbucket ever returns a stripped `inline` object
        // without `path`, we should still parse the comment and degrade
        // gracefully rather than fail the entire `list_pr_comments` call.
        let json = serde_json::json!({ "to": 42 });
        let inline: Inline = serde_json::from_value(json).expect("stripped inline must parse");
        assert_eq!(inline.path, "");
        assert_eq!(inline.to, Some(42));
        // format renders as ":42" — ugly but survivable, and only surfaces if
        // Bitbucket genuinely omits `path`, which is not documented behaviour.
        assert_eq!(format_comment_location(Some(&inline)), ":42");
    }
}
