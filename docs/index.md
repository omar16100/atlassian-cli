# Documentation index

Start here. Every document in `docs/` is listed below; add a row when you add a
file.

## Conventions

**Naming.** Dated documents use `DDMMYYYY_topic.md` and describe a specific piece
of work: what changed, why, and what it means for users. Evergreen documents use
`topic.md` and are kept current rather than superseded.

**Categories and required sections.**

| Category | Naming | Required sections |
| --- | --- | --- |
| Architecture | `topic.md` | Context, containers, components, data flows |
| Feature / change | `DDMMYYYY_topic.md` | Status, problem, design notes, limitations, tests |
| Plan | `DDMMYYYY_topic_plan.md` | Context, approach, verification; updated as work progresses |
| Roadmap / status | `topic.md` | Kept current, no date prefix |

**Status lines.** A dated feature document opens with a one-line status
(`shipped in vX.Y.Z (PR #N)`, `in progress on <branch>`, `abandoned, see ...`).
Update it when the work lands; a stale branch name in a merged document is worse
than no status at all.

## Architecture

| Document | What it covers |
| --- | --- |
| [c4model.md](c4model.md) | **Source of truth for architecture.** Containers, components, services, dependencies and data flows. Read before any architectural change; update in the same PR. |

## Direction

| Document | What it covers |
| --- | --- |
| [vision.md](vision.md) | Opportunity, positioning, differentiation against ACLI and Appfire |
| [plan.md](plan.md) | Phase completion plan per product area |
| [status.md](status.md) | Per-phase implementation, test and documentation status |
| [todo.md](todo.md) | Roadmap checklist across all phases |

Note: the repository-root `todo.md` is a different file. It is the running log of
changes made, newest last; `docs/todo.md` is the forward-looking roadmap.

## Features and changes

| Document | Date | What it covers |
| --- | --- | --- |
| [23122026_bb_pr_get_approvers.md](23122026_bb_pr_get_approvers.md) | 2026-12-23 | `bb pr get` gets an `approvers` list with every participant who approved, whatever their role, so the names are no longer lost when only a count is shown; design approved, not yet implemented |
| [11122026_attachment_download_and_api_redirects.md](11122026_attachment_download_and_api_redirects.md) | 2026-12-11 | `confluence attachment download` gets `--output -`, a default file name, `--force`, `-o` and `--page <ID> --dir <DIR>` (from PR #205); the Jira and Confluence downloads share one set of file name rules (filtered ids, case-insensitive duplicates, binary refused for a terminal); `api` explains a redirect to another site and names the typed command, and still does not follow it |
| [20112026_quiet_default_logging.md](20112026_quiet_default_logging.md) | 2026-11-20 | The default log level is `warn`, so a successful command writes nothing to stderr and `2>&1` no longer puts `INFO` lines into JSON; `RUST_LOG=info` and `--debug` show them; `auth login` and `auth logout` confirm on stdout |
| [20112026_bb_repo_flag.md](20112026_bb_repo_flag.md) | 2026-11-20 | `--repo` was rejected by `bb pr`, `bb branch`, `bb commit` and the other Bitbucket repository commands: each one now accepts `[REPO]`, `--repo` and the Git remote with the rules of the pipeline commands, and commands that delete do not read the Git remote |
| [20112026_bb_repo_flag.md](20112026_bb_repo_flag.md) | 2026-11-20 | `--repo` was rejected by `bb pr`, `bb branch`, `bb commit` and the other Bitbucket repository commands: each one now accepts `[REPO]`, `--repo` and the Git remote with the rules of the pipeline commands, and commands that delete, that are not reversible, or that give access do not read the Git remote |
| [20112026_bb_browse_file_content.md](20112026_bb_browse_file_content.md) | 2026-11-20 | `bb commit browse --path <file>` prints the file content with the bytes unchanged (a `format=meta` request tells a file from a directory), `--output` and `--force` write it to a file, and the path values in the request are encoded |
| [20112026_bb_json_output_keys.md](20112026_bb_json_output_keys.md) | 2026-11-20 | The long help of `bb pr get`, `pr list`, `pipeline get`, `pipeline list` and `pipeline steps` lists the JSON output keys from one table for each output, tests keep the help equal to the rows, and pipeline JSON and YAML get the full `commit_hash` |
| [20112026_help_global_options_and_aliases.md](20112026_help_global_options_and_aliases.md) | 2026-11-20 | `--help` prints the six global options below a `Global options:` heading, `jira issue comment` and `jira issue link` are visible aliases, and the reason why `confluence search content` has no alias |
| [20112026_jira_assignee_email_lookup.md](20112026_jira_assignee_email_lookup.md) | 2026-11-20 | `--assignee <email>` sent the email address as an account ID: a resolver in `jira/users.rs` looks up an email address or `me` for issue create, assign, bulk assign, bulk import and watchers, and `jira user search` lists account IDs |
| [20112026_jira_assignee_email_lookup.md](20112026_jira_assignee_email_lookup.md) | 2026-11-20 | `--assignee <email>` sent the email address as an account ID: a resolver in `jira/users.rs` looks up an email address or `me` for issue create, update (new `--assignee`), assign, bulk assign, bulk import and watchers, and `jira user search` lists account IDs |
| [20112026_confluence_page_get_folder_hint.md](20112026_confluence_page_get_folder_hint.md) | 2026-11-20 | `confluence page get`, `update` and `publish` explain a 404: one probe of the folder endpoint, a hint that names `confluence folder get <id>` for a folder ID, and the probable causes for other IDs |
| [20112026_confluence_list_limit.md](20112026_confluence_list_limit.md) | 2026-11-20 | `confluence space list`, `page list` and `blog list`: `--limit` is a total, the page size is clamped to the v2 maximum of 250, next pages are followed, `--limit 0` returns all, and a truncated result warns on stderr |
| [20112026_confluence_restriction_requests.md](20112026_confluence_restriction_requests.md) | 2026-11-20 | `confluence page add-restriction` sends the request body of the REST specification (a `results` array, `accountId` for a user, `id` for a group) and checks `--operation` and `--subject-type` before the request; verified against the specification, not against a live site |
| [20112026_confluence_remove_restriction_endpoint.md](20112026_confluence_remove_restriction_endpoint.md) | 2026-11-20 | `confluence page remove-restriction` sends the `byOperation` request for one user or one group; before, it sent the DELETE that the REST specification describes as the removal of all restrictions; verified against the specification, not against a live site |
| [20112026_confluence_restriction_requests.md](20112026_confluence_restriction_requests.md) | 2026-11-20 | `confluence page add-restriction` sends the request body of the REST specification (a `results` array, `accountId` for a user, `id` for a group) accepts only the documented values of `--operation` and `--subject-type`, and refuses an empty `--subject-id`; verified against the specification, not against a live site |
| [20112026_bb_pr_list_page_size.md](20112026_bb_pr_list_page_size.md) | 2026-11-20 | `bb pr list --limit 0` and limits above 50 failed with "Invalid pagelen": the pull request list gets pages of 50 at most and follows the next pages; the page sizes of the other Bitbucket list commands, for a check on a real site |
| [20112026_download_body_retry.md](20112026_download_body_retry.md) | 2026-11-20 | `bb pipeline logs` failed at times with "error decoding response body": downloads (`get_text`, `get_bytes`) retry when the body stops, have a read timeout of 30 seconds and a limit of 300 seconds, and report `ApiError::BodyReadFailed` |
| [20112026_replace_chrono.md](20112026_replace_chrono.md) | 2026-11-20 | The unmaintained `chrono` crate (RUSTSEC-2026-0543) is replaced by `jiff` in the CLI and by the standard library in the API crate: the crate choice, a strict RFC 3339 parser, characterisation tests that pin the output, and the advisory exception removed from `deny.toml` |
| [27102026_path_identifier_encoding.md](27102026_path_identifier_encoding.md) | 2026-10-27 | Identifiers in write and delete request paths are percent-encoded in every product through one shared helper (`atlassian_cli_api::path::encode_path_segment`), including the multipart uploads, and Bitbucket names read from git remotes are validated; included in v0.13.0 |
| [27102026_confluence_bulk_delete_safety.md](27102026_confluence_bulk_delete_safety.md) | 2026-10-27 | `confluence bulk delete` deleted every CQL match immediately: listing by default, `--execute` plus a typed match count or `--yes`, hidden deprecated `--dry-run`; included in v0.13.0 |
| [27102026_jira_bulk_safety.md](27102026_jira_bulk_safety.md) | 2026-10-27 | `jira bulk transition`, `assign` and `label` changed every match at once, and `transition` sent the first issue's transition ID to all issues: listing by default, `--execute` plus typed confirmation, `--labels` required, and the transition resolved per issue |
| [28092026_feedback_open_items.md](28092026_feedback_open_items.md) | 2026-09-28 | Paused pipelines report `PAUSED` (exit code 3), plain pipeline JSON, single objects render as tables, `[REPO]` on pipeline commands, `--debug` traces requests, `pr update --reviewers`; shipped in 0.10.0 |
| [17092026_changelog_and_release_notes.md](17092026_changelog_and_release_notes.md) | 2026-09-17 | Root `CHANGELOG.md` in Keep a Changelog format with all 37 releases backfilled, release notes drawn from it by cargo-dist, and a root `AGENTS.md` carrying the release runbook; shipped in 0.9.2 |
| [12092026_site_url_move.md](12092026_site_url_move.md) | 2026-09-12 | Project site moved to `atlassian-cli.pages.dev`: `Cargo.toml` homepage, README, SECURITY and docs links retargeted, plus an idempotent crates.io publish; shipped in 0.9.1 |
| [07092026_bulk_delete_branches_safety.md](07092026_bulk_delete_branches_safety.md) | 2026-09-07 | `bb bulk` deleted unmerged branches and mislabelled a feature-disable as archiving: honest naming, listing by default, `--execute` plus typed confirmation, and ref-name path encoding |
| [28082026_wiki_base_url_normalisation.md](28082026_wiki_base_url_normalisation.md) | 2026-08-28 | A `/wiki` base URL no longer doubles the segment: site-root normalisation for Jira, Confluence and JSM clients |
| [26082026_jira_field_selection.md](26082026_jira_field_selection.md) | 2026-08-26 | `--fields` on `jira issue get` and `search`: ids or display names, ordered columns, and ordered rendering in `crates/output` |
| [26082026_auth_product_dispatch.md](26082026_auth_product_dispatch.md) | 2026-08-26 | `auth whoami`/`test`/`status` dispatch on the profile's product, the `--space` filter fix, and 401s that keep the server's reason |
| [16082026_bb_pr_reviewer_status.md](16082026_bb_pr_reviewer_status.md) | 2026-08-16 | `bb pr reviewers` listing with approval status, `--all`, and the `--add` endpoint fix |
| [23082026_xdg_config_paths.md](23082026_xdg_config_paths.md) | 2026-08-23 | XDG config directory resolution, `--config-dir`, legacy migration and 0600/0700 permissions |
| [22082026_confluence_inline_comments.md](22082026_confluence_inline_comments.md) | 2026-08-22 | Confluence inline comments, thread replies, cursor pagination and storage-format escaping |
| [20082026_bitbucket_pr_inline_comments.md](20082026_bitbucket_pr_inline_comments.md) | 2026-08-20 | Inline pull request comments: `bb pr comment --path/--line/--side`, and the `location` column on `pr comments` |
| [10082026_raw_api_passthrough.md](10082026_raw_api_passthrough.md) | 2026-08-10 | `jira api` raw authenticated REST passthrough, `ApiClient::request_raw`, origin and redirect safety |
| [10082026_jira_attachments.md](10082026_jira_attachments.md) | 2026-08-10 | `jira attachment` group: list, get, download (single, stdout, bulk), upload, delete |
| [02042026_jira_search_migration.md](02042026_jira_search_migration.md) | 2026-04-02 | Migration to `/rest/api/3/search/jql` after the old endpoint was removed |
| [14042026_jira_custom_fields.md](14042026_jira_custom_fields.md) | 2026-04-14 | `--field KEY=JSON_VALUE` on issue create/update and bulk |
| [14032026_pipeline_ux_fixes_2.md](14032026_pipeline_ux_fixes_2.md) | 2026-03-14 | Second round of Bitbucket pipeline UX fixes |
| [11032026_pipeline_ux_fixes.md](11032026_pipeline_ux_fixes.md) | 2026-03-11 | Git remote detection, pipeline commands, output formatting, error messages |
| [20022026_bitbucket_bearer_auth.md](20022026_bitbucket_bearer_auth.md) | 2026-02-20 | Bitbucket bearer token support alongside app passwords |
| [14012026.md](14012026.md) | 2026-01-14 | JSM, Opsgenie and Bamboo implementation |
| [26122025.md](26122025.md) | 2025-12-26 | Confluence draft publishing fix |

## Plans

Per-task working documents, updated as the work progresses. A plan is retired
once its work ships and the change is written up under "Features and changes".

| Document | Date | What it covers |
| --- | --- | --- |
| [11122026_release_0_15_0_plan.md](11122026_release_0_15_0_plan.md) | 2026-12-11 | Release 0.15.0: the Confluence attachment download, the shared download rules, the api redirect error and four dependency advisories (#208, from #205 and #206); why a minor version, and the checks before and after the tag |
| [11122026_issue_204_attachment_download_plan.md](11122026_issue_204_attachment_download_plan.md) | 2026-12-11 | Issue #204: the review of PR #205, PR #206 and the three newer `serde_json` advisories behind the failing Security workflow, the shared download module, and the decision not to follow a redirect to another site in `api` |
| [21112026_release_0_14_1_plan.md](21112026_release_0_14_1_plan.md) | 2026-11-21 | Release 0.14.1: the same code as 0.14.0 with the corrected release workflow, because 0.14.0 reached crates.io only; the runner check before the tag and the release procedure |
| [21112026_release_0_14_0_plan.md](21112026_release_0_14_0_plan.md) | 2026-11-21 | Release 0.14.0 (crates.io only, no GitHub Release: the macOS release jobs could not run): the seventeen pull requests #184 to #200, why a minor version (new commands, behaviour changes for scripts, two API crate changes), the grouped changelog, the lockfile correction, and the release procedure |
| [28102026_release_0_13_0_plan.md](28102026_release_0_13_0_plan.md) | 2026-10-28 | PR #179 combines bulk safety, identifier guards, Confluence pagination and security updates. The release procedure covers notes, CI, the tag, crates.io and Homebrew |
| [27092026_release_0_9_3_plan.md](27092026_release_0_9_3_plan.md) | 2026-09-27 | Release 0.9.3: `--export-format` and the export panic fix (#146), the openssl security bump (#148); version choice against past releases, runbook steps, and post-release checks of the GitHub Release, crates.io and the Homebrew formula; shipped in 0.9.3 |
| [27092026_neutral_fixtures_plan.md](27092026_neutral_fixtures_plan.md) | 2026-09-27 | Employer-linked names replaced with neutral `parse_git_remote` fixtures and dropped from `todo.md`; README test counts re-measured at `e3dc5b1` (927 passed, 1 ignored) |
| [27092026_bulk_export_format_fix_plan.md](27092026_bulk_export_format_fix_plan.md) | 2026-09-27 | `jira bulk export`, `jira audit export` and `confluence bulk export` panicked on a clash with the global `--format`: `--export-format`, a CLI-wide clap definition guard, panic-aware docs example tests; and the orphaned root `uv.lock` behind the failing Dependabot `uv` jobs removed |
| [27092026_readme_accuracy_plan.md](27092026_readme_accuracy_plan.md) | 2026-09-27 | README accuracy pass: dated test counts, CI and release platforms as they are (no Windows), Opsgenie, Bamboo and JSM described from the code, em dashes and personal paths removed |
| [27092026_argon2_0_6_deps_bump_plan.md](27092026_argon2_0_6_deps_bump_plan.md) | 2026-09-27 | Production dependency bump (supersedes Dependabot #143): argon2 0.6 without changing the credential key, a known-answer test for `derive_key`, a manual real-file decrypt check, and a dirs 7 path regression test |
| [28092026_release_0_10_0_plan.md](28092026_release_0_10_0_plan.md) | 2026-09-28 | Release 0.10.0: changelog promotion, version bump, why a minor bump (script-visible default output, pipeline JSON and exit code changes); shipped, with release verification |
| [16102026_release_0_12_0_plan.md](16102026_release_0_12_0_plan.md) | 2026-10-16 | Release 0.12.0 (shipped, tag `v0.12.0`): the comment visibility feature (#170), changelog promotion, version bump, verification record |
| [16102026_release_0_11_0_plan.md](16102026_release_0_11_0_plan.md) | 2026-10-16 | Release 0.11.0 (shipped, tag `v0.11.0`): changelog promotion, version bump, why a minor bump (a project choice: new public API and a deprecation in `atlassian-cli-api`, commands and output unchanged), verification record |
| [16102026_dependency_cuts_plan.md](16102026_dependency_cuts_plan.md) | 2026-10-16 | Dependency reduction plan: the unused second TLS stack in reqwest, unused declarations in four crates, tokio features, `backoff`, `urlencoding`, duplicate versions, and what to keep and why |
| [28092026_feedback_open_items_plan.md](28092026_feedback_open_items_plan.md) | 2026-09-28 | The six reported items still open on 0.9.3: paused pipeline state, clean pipeline JSON, single-object tables, positional repo on pipeline commands, `--debug`, `pr update --reviewers` |
| [08092026_remaining_hardening.md](08092026_remaining_hardening.md) | 2026-09-08 | Open follow-up work found while remediating the 17 reported findings: path building by interpolation, unconfirmed deletes, pagination gaps outside Bitbucket, `-f json` holdouts, misdescriptive naming |
| [07092026_cli_feedback_remediation_plan.md](07092026_cli_feedback_remediation_plan.md) | 2026-09-07 | Triage and remediation of 17 findings (14 reported, 3 found in review): silent truncation and shared pagination, list-output envelope, product-agnostic `api` passthrough, scope handling, Bitbucket permission endpoints, reviewer resolution |

## Examples

| Path | What it covers |
| --- | --- |
| [examples/](examples) | Runnable scripts per product: Confluence doc pipeline, space backup, bulk cleanup; Jira bulk transition, sprint report, project cleanup; Bitbucket PR automation, repo audit, branch cleanup |

## User-facing documentation

Command reference and how-to guides live on the project site
(atlassian-cli.pages.dev), which is maintained in a separate repository.
`README.md` in this repository carries the installation instructions and a
command overview.

The repository root also holds `CHANGELOG.md`, the per-version record of
user-facing change and the source of every GitHub Release body, and `AGENTS.md`,
which carries the release runbook and the conventions an agent needs.
