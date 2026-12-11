use anyhow::Result;
use atlassian_cli_api::ApiClient;
use atlassian_cli_output::OutputRenderer;
use clap::{Args, Subcommand};

use crate::commands::common::{resolve_export_format, ExportFormat};

// Submodules
mod analytics;
mod attachments;
mod bulk;
mod folders;
mod pages;
mod search;
mod spaces;
pub mod utils;

#[cfg(test)]
mod path_encoding_tests;

use utils::ConfluenceContext;

#[derive(Args, Debug, Clone)]
pub struct ConfluenceArgs {
    #[command(subcommand)]
    command: ConfluenceCommands,
}

#[derive(Subcommand, Debug, Clone)]
enum ConfluenceCommands {
    /// Call any Confluence REST endpoint with the profile's credentials.
    ///
    /// The escape hatch for anything the typed commands do not expose. Paths
    /// are relative to the profile's site, e.g. /wiki/api/v2/pages.
    #[command(
        long_about = "Call any Confluence REST endpoint with the profile's credentials.\n\nThe escape hatch for fields the typed commands drop. Paths are relative to the profile's site root, so they carry their own /wiki prefix.\n\nExamples:\n  confluence api /wiki/api/v2/pages\n  confluence api /wiki/rest/api/user/current\n\nPaths must resolve to the profile's own site, and cross-origin redirects are\nreturned rather than followed: for attachment bytes use\n`confluence attachment download`. -i prints the status and the headers,\nLocation included."
    )]
    Api(crate::commands::api::ApiArgs),

    /// Space operations
    #[command(subcommand)]
    Space(SpaceCommands),

    /// Page operations
    #[command(subcommand)]
    Page(PageCommands),

    /// Folder operations (v2 Folder API)
    #[command(subcommand)]
    Folder(FolderCommands),

    /// Blog post operations
    #[command(subcommand)]
    Blog(BlogCommands),

    /// Attachment operations
    #[command(subcommand)]
    Attachment(AttachmentCommands),

    /// Search operations
    #[command(subcommand)]
    Search(SearchCommands),

    /// Bulk operations
    #[command(subcommand)]
    Bulk(BulkCommands),

    /// Analytics operations
    #[command(subcommand)]
    Analytics(AnalyticsCommands),
}

#[derive(Subcommand, Debug, Clone)]
enum SpaceCommands {
    /// List spaces
    #[command(
        long_about = "List spaces.\n\nExamples:\n  confluence space list\n  confluence space list --limit 50\n  confluence space list --space-type global"
    )]
    List {
        /// Maximum total results (0 for all; default: 25)
        #[arg(long)]
        limit: Option<usize>,
        /// Filter by space type (global, personal)
        #[arg(long)]
        space_type: Option<String>,
    },
    /// Get space details
    #[command(long_about = "Get space details.\n\nExamples:\n  confluence space get TEAM")]
    Get {
        /// Space key (e.g., TEAM)
        key: String,
    },
    /// Create a new space
    #[command(
        long_about = "Create a new space.\n\nExamples:\n  confluence space create --key TEAM --name \"Team Space\"\n  confluence space create --key DOCS --name \"Documentation\" --description \"Project docs\""
    )]
    Create {
        /// Space key (e.g., TEAM)
        #[arg(long)]
        key: String,
        /// Space name
        #[arg(long)]
        name: String,
        /// Space description
        #[arg(long)]
        description: Option<String>,
    },
    /// Update space
    Update {
        /// Space ID
        space_id: String,
        /// New space name
        #[arg(long)]
        name: Option<String>,
        /// New space description
        #[arg(long)]
        description: Option<String>,
    },
    /// Delete space
    Delete {
        /// Space ID
        space_id: String,
        /// Force deletion without confirmation
        #[arg(long)]
        force: bool,
    },
    /// Get space permissions
    Permissions {
        /// Space key
        key: String,
    },
    /// Add space permission
    AddPermission {
        /// Space key
        key: String,
        /// Permission type (read, write, admin)
        #[arg(long)]
        permission: String,
        /// Subject type (user, group)
        #[arg(long)]
        subject_type: String,
        /// Subject identifier (user ID or group name)
        #[arg(long)]
        subject_id: String,
    },
}

#[derive(Subcommand, Debug, Clone)]
enum FolderCommands {
    /// Get folder details by ID
    #[command(
        long_about = "Get folder details by ID.\n\nExamples:\n  confluence folder get 3309240341"
    )]
    Get {
        /// Folder ID
        folder_id: String,
    },
    /// Create a new folder
    #[command(
        long_about = "Create a folder in a space.\n\nExamples:\n  confluence folder create --space TEAM --title \"Architecture\"\n  confluence folder create --space TEAM --title \"Diagrams\" --parent 3302031761"
    )]
    Create {
        /// Space key (e.g., TEAM)
        #[arg(long)]
        space: String,
        /// Folder title
        #[arg(long)]
        title: String,
        /// Parent folder or page ID
        #[arg(long)]
        parent: Option<String>,
    },
    /// Delete a folder
    Delete {
        /// Folder ID
        folder_id: String,
        /// Force deletion without confirmation
        #[arg(long)]
        force: bool,
    },
}

/// `--kind` for `page add-comment`. Mirrors `pages::CommentKind`, which is the
/// API-facing type; keeping them separate stops clap derives leaking into the
/// module that talks to Confluence.
#[derive(Copy, Clone, Debug, PartialEq, Eq, clap::ValueEnum)]
enum CommentKindArg {
    Footer,
    Inline,
}

impl From<CommentKindArg> for pages::CommentKind {
    fn from(value: CommentKindArg) -> Self {
        match value {
            CommentKindArg::Footer => pages::CommentKind::Footer,
            CommentKindArg::Inline => pages::CommentKind::Inline,
        }
    }
}

#[derive(Subcommand, Debug, Clone)]
enum PageCommands {
    /// List pages
    List {
        /// Filter by space key
        #[arg(long)]
        space: Option<String>,
        /// Maximum total results (0 for all; default: 25)
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Get page details
    Get {
        /// Page ID
        page_id: String,
        /// Output only the page body content (HTML or markdown)
        #[arg(long)]
        body_only: bool,
    },
    /// Create a new page
    Create {
        /// Space ID
        #[arg(long)]
        space: String,
        /// Page title
        #[arg(long)]
        title: String,
        /// Body content file (HTML storage format)
        #[arg(long)]
        body: Option<std::path::PathBuf>,
        /// Parent page ID
        #[arg(long)]
        parent: Option<String>,
    },
    /// Update a page
    Update {
        /// Page ID
        page_id: String,
        /// New page title
        #[arg(long)]
        title: Option<String>,
        /// New body content file (HTML storage format)
        #[arg(long)]
        body: Option<std::path::PathBuf>,
        /// Target status: current (published) or draft
        #[arg(long, value_parser = ["current", "draft"])]
        status: Option<String>,
        /// Version message for audit trail
        #[arg(long)]
        message: Option<String>,
    },
    /// Publish a draft page for the first time
    Publish {
        /// Page ID
        page_id: String,
        /// Body content file (HTML storage format) - required for publishing
        #[arg(long)]
        body: std::path::PathBuf,
        /// Page title (uses existing if not specified)
        #[arg(long)]
        title: Option<String>,
        /// Version message for audit trail
        #[arg(long)]
        message: Option<String>,
    },
    /// Delete a page
    Delete {
        /// Page ID
        page_id: String,
        /// Force deletion without confirmation
        #[arg(long)]
        force: bool,
    },
    /// List page versions
    Versions {
        /// Page ID
        page_id: String,
    },
    /// Add label to page
    AddLabel {
        /// Page ID
        page_id: String,
        /// Label name
        label: String,
    },
    /// Remove label from page
    RemoveLabel {
        /// Page ID
        page_id: String,
        /// Label name
        label: String,
    },
    /// List page comments
    #[command(long_about = "List a page's comments.\n\n\
        Covers both footer comments and inline ones (the highlight-and-comment kind), which\n\
        Confluence keeps in separate collections. The `kind` column says which a comment is,\n\
        and is also what you pass to `add-comment --kind` when replying.\n\n\
        Examples:\n  \
        confluence page comments 12345\n  \
        confluence page comments 12345 --full\n  \
        confluence page comments 12345 --replies    # walk each thread")]
    Comments {
        /// Page ID
        page_id: String,
        /// Show full comment body instead of truncated preview
        #[arg(long)]
        full: bool,
        /// Also fetch replies to each comment. One request per thread root
        #[arg(long)]
        replies: bool,
    },
    /// Add a comment to a page, or reply to an existing thread
    #[command(
        long_about = "Add a comment to a page, or reply to an existing thread.\n\n\
        Examples:\n  \
        confluence page add-comment 12345 \"Looks good\"\n  \
        confluence page add-comment 12345 \"Agreed\" --parent 98765\n  \
        confluence page add-comment 12345 \"Agreed\" --parent 98765 --kind inline\n\n\
        --kind must match the thread you are replying to; Confluence will not accept a footer\n\
        reply to an inline thread. `page comments` shows each comment's kind."
    )]
    AddComment {
        /// Page ID
        page_id: String,
        /// Comment text
        comment: String,
        /// Reply to this comment instead of starting a new thread
        #[arg(long)]
        parent: Option<String>,
        /// Which collection the comment belongs to. Must match the parent when replying
        #[arg(long, value_enum, default_value_t = CommentKindArg::Footer)]
        kind: CommentKindArg,
    },
    /// Get page restrictions
    GetRestrictions {
        /// Page ID
        page_id: String,
    },
    /// Add page restriction
    AddRestriction {
        /// Page ID
        page_id: String,
        /// Operation that the restriction applies to
        #[arg(long, value_parser = ["read", "update"])]
        operation: String,
        /// Subject type
        #[arg(long, value_parser = ["user", "group"])]
        subject_type: String,
        /// Subject identifier (user account ID or group ID)
        #[arg(long)]
        subject_id: String,
    },
    /// Remove page restriction
    RemoveRestriction {
        /// Page ID
        page_id: String,
        /// Operation that the restriction applies to
        #[arg(long, value_parser = ["read", "update"])]
        operation: String,
        /// Subject type
        #[arg(long, value_parser = ["user", "group"])]
        subject_type: String,
        /// Subject identifier (user account ID or group ID)
        #[arg(long)]
        subject_id: String,
    },
}

#[derive(Subcommand, Debug, Clone)]
enum BlogCommands {
    /// List blog posts
    List {
        /// Filter by space ID
        #[arg(long)]
        space: Option<String>,
        /// Maximum total results (0 for all; default: 25)
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Get blog post details
    Get {
        /// Blog post ID
        blogpost_id: String,
        /// Output only the blog post body content (HTML or markdown)
        #[arg(long)]
        body_only: bool,
    },
    /// Create a blog post
    Create {
        /// Space ID
        #[arg(long)]
        space: String,
        /// Blog post title
        #[arg(long)]
        title: String,
        /// Body content file (HTML storage format)
        #[arg(long)]
        body: Option<std::path::PathBuf>,
    },
    /// Update a blog post
    Update {
        /// Blog post ID
        blogpost_id: String,
        /// New blog post title
        #[arg(long)]
        title: Option<String>,
        /// New body content file (HTML storage format)
        #[arg(long)]
        body: Option<std::path::PathBuf>,
        /// Target status: current (published) or draft
        #[arg(long, value_parser = ["current", "draft"])]
        status: Option<String>,
        /// Version message for audit trail
        #[arg(long)]
        message: Option<String>,
    },
    /// Publish a draft blog post for the first time
    Publish {
        /// Blog post ID
        blogpost_id: String,
        /// Body content file (HTML storage format) - required for publishing
        #[arg(long)]
        body: std::path::PathBuf,
        /// Blog post title (uses existing if not specified)
        #[arg(long)]
        title: Option<String>,
        /// Version message for audit trail
        #[arg(long)]
        message: Option<String>,
    },
    /// Delete a blog post
    Delete {
        /// Blog post ID
        blogpost_id: String,
        /// Force deletion without confirmation
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand, Debug, Clone)]
enum AttachmentCommands {
    /// List attachments for a page
    List {
        /// Page ID
        page_id: String,
    },
    /// Get attachment details
    Get {
        /// Attachment ID
        attachment_id: String,
    },
    /// Upload an attachment
    Upload {
        /// Page ID
        page_id: String,
        /// File path to upload
        #[arg(long)]
        file: std::path::PathBuf,
        /// Optional comment
        #[arg(long)]
        comment: Option<String>,
    },
    /// Download an attachment, or all attachments of a page
    #[command(
        long_about = "Download an attachment, or all attachments of a page.\n\nExamples:\n  \
        confluence attachment download att10001                     # -> ./<attachment title>\n  \
        confluence attachment download att10001 --output ./logo.png\n  \
        confluence attachment download att10001 --output - | file -  # stream to stdout\n  \
        confluence attachment download --page 12345 --dir ./attachments\n\n\
        An existing file is not overwritten without --force. File names taken from the\n\
        server are reduced to their last path component, so a title cannot write\n\
        outside the target directory. With --page, a second attachment with the same\n\
        name (case is ignored) gets its ID as a prefix. --output - refuses binary\n\
        content when stdout is a terminal."
    )]
    Download {
        /// Attachment ID. Omit it and pass --page to download every attachment of a page
        #[arg(required_unless_present = "page")]
        attachment_id: Option<String>,
        /// Output file path, or `-` for stdout. Default: the attachment title in the current directory
        #[arg(long, short = 'o', conflicts_with_all = ["page", "dir"])]
        output: Option<std::path::PathBuf>,
        /// Download every attachment of this page
        #[arg(long, conflicts_with = "attachment_id")]
        page: Option<String>,
        /// Directory for --page downloads (created if missing). Default: the current directory
        //
        // `requires = "page"` alone is not enough: clap does not enforce it
        // when `attachment_id` is present, so `download <ID> --dir x` ignored
        // --dir. The explicit conflict makes it a usage error, as in
        // `jira attachment download`.
        #[arg(long, requires = "page", conflicts_with = "attachment_id")]
        dir: Option<std::path::PathBuf>,
        /// Overwrite existing files
        #[arg(long)]
        force: bool,
    },
    /// Delete an attachment
    Delete {
        /// Attachment ID
        attachment_id: String,
        /// Force deletion without confirmation
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand, Debug, Clone)]
enum SearchCommands {
    /// Search using CQL
    #[command(
        long_about = "Search using CQL (Confluence Query Language).\n\nExamples:\n  confluence search cql 'space = TEAM AND type = page'\n  confluence search cql 'label = important' --limit 50"
    )]
    Cql {
        /// CQL query
        query: String,
        /// Maximum total results (0 for all; default: 25)
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Text search
    #[command(
        long_about = "Full text search.\n\nExamples:\n  confluence search text 'meeting notes'\n  confluence search text 'project update' --limit 20"
    )]
    Text {
        /// Search query
        query: String,
        /// Maximum total results (0 for all; default: 25)
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Search in space
    #[command(
        long_about = "Search within a specific space.\n\nExamples:\n  confluence search in-space TEAM 'release notes'\n  confluence search in-space DOCS 'api reference' --limit 10"
    )]
    InSpace {
        /// Space key (e.g., TEAM)
        space: String,
        /// Search query
        query: String,
        /// Maximum total results (0 for all; default: 25)
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Search using filter parameters
    #[command(
        long_about = "Search using filter parameters.\n\nExamples:\n  confluence search params --space TEAM --type page\n  confluence search params --creator @me --label important"
    )]
    Params {
        /// Filter by space key
        #[arg(long)]
        space: Option<String>,

        /// Filter by content type (page, blogpost, attachment)
        #[arg(long)]
        r#type: Option<String>,

        /// Filter by creator (use @me for current user)
        #[arg(long)]
        creator: Option<String>,

        /// Filter by label (repeatable)
        #[arg(long, num_args = 0..)]
        label: Vec<String>,

        /// Search in title
        #[arg(long)]
        title: Option<String>,

        /// Free text search
        #[arg(long)]
        text: Option<String>,

        /// Display generated CQL query
        #[arg(long)]
        show_query: bool,

        /// Maximum total results (0 for all; default: 25)
        #[arg(long, default_value_t = 25)]
        limit: usize,
    },
}

#[derive(Subcommand, Debug, Clone)]
enum BulkCommands {
    /// Bulk delete pages. Lists the matches by default; pass --execute to delete.
    ///
    /// Without --execute the pages matching --cql are only listed and nothing is
    /// deleted. With --execute the matching pages are moved to the trash after
    /// you type the match count back, or immediately with --yes. Only the first
    /// search page (up to 1000 pages) is covered per run.
    Delete {
        /// CQL query to select pages
        #[arg(long)]
        cql: String,
        /// Delete the matched pages. Without this, they are only listed.
        #[arg(long)]
        execute: bool,
        /// Skip the typed confirmation required by --execute.
        #[arg(long)]
        yes: bool,
        /// Deprecated: listing is now the default. Cannot be combined with
        /// --execute, which it would otherwise silently override.
        #[arg(long, hide = true, conflicts_with = "execute")]
        dry_run: bool,
        /// Concurrency level
        #[arg(long, default_value_t = 4)]
        concurrency: usize,
    },
    /// Bulk add labels
    AddLabels {
        /// CQL query to select pages
        #[arg(long)]
        cql: String,
        /// Labels to add (comma-separated)
        #[arg(long, value_delimiter = ',')]
        labels: Vec<String>,
        /// Dry run mode
        #[arg(long)]
        dry_run: bool,
        /// Concurrency level
        #[arg(long, default_value_t = 4)]
        concurrency: usize,
    },
    /// Bulk export pages
    Export {
        /// CQL query to select pages
        #[arg(long)]
        cql: String,
        /// Output file path
        #[arg(long)]
        output: std::path::PathBuf,
        /// File format written to --output [default: the global --format when
        /// that is json or csv, otherwise json]
        #[arg(long, value_enum, ignore_case = true)]
        export_format: Option<ExportFormat>,
    },
}

#[derive(Subcommand, Debug, Clone)]
enum AnalyticsCommands {
    /// Get page view statistics
    PageViews {
        /// Page ID
        page_id: String,
        /// From date (YYYY-MM-DD)
        #[arg(long)]
        from: Option<String>,
    },
    /// Get space analytics
    SpaceStats {
        /// Space key
        space_key: String,
    },
}

pub async fn execute(
    args: ConfluenceArgs,
    client: ApiClient,
    renderer: &OutputRenderer,
) -> Result<()> {
    let ctx = ConfluenceContext { client, renderer };

    match args.command {
        ConfluenceCommands::Api(api_args) => {
            crate::commands::api::run(&ctx.client, ctx.renderer, api_args).await
        }
        ConfluenceCommands::Space(cmd) => match cmd {
            SpaceCommands::List { limit, space_type } => {
                spaces::list_spaces(&ctx, limit, space_type.as_deref()).await
            }
            SpaceCommands::Get { key } => spaces::get_space(&ctx, &key).await,
            SpaceCommands::Create {
                key,
                name,
                description,
            } => spaces::create_space(&ctx, &key, &name, description.as_deref()).await,
            SpaceCommands::Update {
                space_id,
                name,
                description,
            } => {
                spaces::update_space(&ctx, &space_id, name.as_deref(), description.as_deref()).await
            }
            SpaceCommands::Delete { space_id, force } => {
                spaces::delete_space(&ctx, &space_id, force).await
            }
            SpaceCommands::Permissions { key } => spaces::get_space_permissions(&ctx, &key).await,
            SpaceCommands::AddPermission {
                key,
                permission,
                subject_type,
                subject_id,
            } => {
                spaces::add_space_permission(&ctx, &key, &permission, &subject_type, &subject_id)
                    .await
            }
        },
        ConfluenceCommands::Page(cmd) => match cmd {
            PageCommands::List { space, limit } => {
                pages::list_pages(&ctx, space.as_deref(), limit).await
            }
            PageCommands::Get { page_id, body_only } => {
                pages::get_page(&ctx, &page_id, body_only).await
            }
            PageCommands::Create {
                space,
                title,
                body,
                parent,
            } => pages::create_page(&ctx, &space, &title, body.as_ref(), parent.as_deref()).await,
            PageCommands::Update {
                page_id,
                title,
                body,
                status,
                message,
            } => {
                pages::update_page(
                    &ctx,
                    &page_id,
                    title.as_deref(),
                    body.as_ref(),
                    status.as_deref(),
                    message.as_deref(),
                )
                .await
            }
            PageCommands::Publish {
                page_id,
                body,
                title,
                message,
            } => {
                pages::publish_page(&ctx, &page_id, title.as_deref(), &body, message.as_deref())
                    .await
            }
            PageCommands::Delete { page_id, force } => {
                pages::delete_page(&ctx, &page_id, force).await
            }
            PageCommands::Versions { page_id } => pages::list_page_versions(&ctx, &page_id).await,
            PageCommands::AddLabel { page_id, label } => {
                pages::add_page_label(&ctx, &page_id, &label).await
            }
            PageCommands::RemoveLabel { page_id, label } => {
                pages::remove_page_label(&ctx, &page_id, &label).await
            }
            PageCommands::Comments {
                page_id,
                full,
                replies,
            } => pages::list_page_comments(&ctx, &page_id, full, replies).await,
            PageCommands::AddComment {
                page_id,
                comment,
                parent,
                kind,
            } => {
                pages::add_page_comment(&ctx, &page_id, &comment, parent.as_deref(), kind.into())
                    .await
            }
            PageCommands::GetRestrictions { page_id } => {
                pages::get_page_restrictions(&ctx, &page_id).await
            }
            PageCommands::AddRestriction {
                page_id,
                operation,
                subject_type,
                subject_id,
            } => {
                pages::add_page_restriction(&ctx, &page_id, &operation, &subject_type, &subject_id)
                    .await
            }
            PageCommands::RemoveRestriction {
                page_id,
                operation,
                subject_type,
                subject_id,
            } => {
                pages::remove_page_restriction(
                    &ctx,
                    &page_id,
                    &operation,
                    &subject_type,
                    &subject_id,
                )
                .await
            }
        },
        ConfluenceCommands::Folder(cmd) => match cmd {
            FolderCommands::Get { folder_id } => folders::get_folder(&ctx, &folder_id).await,
            FolderCommands::Create {
                space,
                title,
                parent,
            } => folders::create_folder(&ctx, &space, &title, parent.as_deref()).await,
            FolderCommands::Delete { folder_id, force } => {
                folders::delete_folder(&ctx, &folder_id, force).await
            }
        },
        ConfluenceCommands::Blog(cmd) => match cmd {
            BlogCommands::List { space, limit } => {
                pages::list_blogposts(&ctx, space.as_deref(), limit).await
            }
            BlogCommands::Get {
                blogpost_id,
                body_only,
            } => pages::get_blogpost(&ctx, &blogpost_id, body_only).await,
            BlogCommands::Create { space, title, body } => {
                pages::create_blog(&ctx, &space, &title, body.as_ref()).await
            }
            BlogCommands::Update {
                blogpost_id,
                title,
                body,
                status,
                message,
            } => {
                pages::update_blogpost(
                    &ctx,
                    &blogpost_id,
                    title.as_deref(),
                    body.as_ref(),
                    status.as_deref(),
                    message.as_deref(),
                )
                .await
            }
            BlogCommands::Publish {
                blogpost_id,
                body,
                title,
                message,
            } => {
                pages::publish_blogpost(
                    &ctx,
                    &blogpost_id,
                    title.as_deref(),
                    &body,
                    message.as_deref(),
                )
                .await
            }
            BlogCommands::Delete { blogpost_id, force } => {
                pages::delete_blogpost(&ctx, &blogpost_id, force).await
            }
        },
        ConfluenceCommands::Attachment(cmd) => match cmd {
            AttachmentCommands::List { page_id } => {
                attachments::list_attachments(&ctx, &page_id).await
            }
            AttachmentCommands::Get { attachment_id } => {
                attachments::get_attachment(&ctx, &attachment_id).await
            }
            AttachmentCommands::Upload {
                page_id,
                file,
                comment,
            } => attachments::upload_attachment(&ctx, &page_id, &file, comment.as_deref()).await,
            AttachmentCommands::Download {
                attachment_id,
                output,
                page,
                dir,
                force,
            } => match (attachment_id, page) {
                (_, Some(page_id)) => {
                    let dir = dir.unwrap_or_else(|| std::path::PathBuf::from("."));
                    attachments::download_page_attachments(&ctx, &page_id, &dir, force).await
                }
                (Some(attachment_id), None) => {
                    attachments::download_attachment(&ctx, &attachment_id, output.as_deref(), force)
                        .await
                }
                // clap's required_unless_present rules this out.
                (None, None) => Err(anyhow::anyhow!("Pass an attachment ID or --page <PAGE_ID>")),
            },
            AttachmentCommands::Delete {
                attachment_id,
                force,
            } => attachments::delete_attachment(&ctx, &attachment_id, force).await,
        },
        ConfluenceCommands::Search(cmd) => match cmd {
            SearchCommands::Cql { query, limit } => search::search_cql(&ctx, &query, limit).await,
            SearchCommands::Text { query, limit } => search::search_text(&ctx, &query, limit).await,
            SearchCommands::InSpace {
                space,
                query,
                limit,
            } => search::search_in_space(&ctx, &space, &query, limit).await,
            SearchCommands::Params {
                space,
                r#type,
                creator,
                label,
                title,
                text,
                show_query,
                limit,
            } => {
                search::search_params(
                    &ctx,
                    space.as_deref(),
                    r#type.as_deref(),
                    creator.as_deref(),
                    &label,
                    title.as_deref(),
                    text.as_deref(),
                    show_query,
                    limit,
                )
                .await
            }
        },
        ConfluenceCommands::Bulk(cmd) => match cmd {
            BulkCommands::Delete {
                cql,
                execute,
                yes,
                dry_run,
                concurrency,
            } => {
                // clap already rejects --dry-run together with --execute; the `&&`
                // keeps --dry-run a veto if that guard is ever removed.
                let execute = execute && !dry_run;
                bulk::bulk_delete_pages(&ctx, &cql, execute, yes, concurrency).await
            }
            BulkCommands::AddLabels {
                cql,
                labels,
                dry_run,
                concurrency,
            } => bulk::bulk_add_labels(&ctx, &cql, labels, dry_run, concurrency).await,
            BulkCommands::Export {
                cql,
                output,
                export_format,
            } => {
                let export_format = resolve_export_format(export_format, ctx.renderer.format());
                bulk::bulk_export_pages(&ctx, &cql, &output, export_format).await
            }
        },
        ConfluenceCommands::Analytics(cmd) => match cmd {
            AnalyticsCommands::PageViews { page_id, from } => {
                analytics::get_page_views(&ctx, &page_id, from.as_deref()).await
            }
            AnalyticsCommands::SpaceStats { space_key } => {
                analytics::get_space_analytics(&ctx, &space_key).await
            }
        },
    }
}
