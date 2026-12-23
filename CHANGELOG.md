# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Entries for 0.5.0 and later are itemised. Earlier releases are summarised: the
early history was rewritten during 0.5.0, so some original commits no longer
resolve. `git log` remains the complete record.

## [Unreleased]

### Added

- `bitbucket pr get` now includes an `approvers` list alongside `approvals` and
  `reviewers`, listing every participant who approved the pull request
  (`REVIEWER` or `PARTICIPANT`) with `name`, `uuid`, `role`, and
  `participated_on`. Omitted when empty or in markdown output. (#215, #214)

## [0.15.0] - 2026-12-11

This release adds `--output -`, a default file name, `--force` and `--page` to
`confluence attachment download`, explains a redirect to another site in `api`,
and corrects four security advisories in dependencies. The `Changed` entries
list the output that scripts can see change. Most of the Confluence work came
from Georg Hildebrand (#205, #206).

### Added

- `confluence attachment download --page <PAGE_ID> [--dir <DIR>]` downloads
  every attachment of a page. It reads all pages of the attachment listing,
  creates the directory, and prints one row for each attachment in the output
  format, as `jira attachment download --issue` does. A second attachment with
  the same name (case is ignored) gets its ID as a prefix. A failed file does
  not stop the others. The command exits 1 when a file fails, or when the
  listing stops before its end. (#205, #204, #208)
- `confluence attachment download <ID> --output -` (or `-o -`) writes the
  attachment bytes to stdout and nothing else. It used to create a file named
  `-`. Without `--output`, the file is named after the attachment title in the
  current directory, with the file name rules of `jira attachment download`.
  (#205, #204, #208)

### Changed

- **Behaviour change:** `confluence attachment download` no longer overwrites
  an existing file. Pass `--force` to overwrite, as with
  `jira attachment download`. (#205)
- `jira api`, `confluence api` and `bb api` explain a redirect to another site.
  The error names the target without its query, because the target of an
  attachment carries an access token there. The hint names the typed download
  command for an attachment path, and `-i` for the full `Location` header. The
  redirect is still not followed. (#204, #208)
- `jira attachment download --output -` and
  `confluence attachment download --output -` refuse binary content when stdout
  is a terminal, with the rule of `api`. Text still goes to the terminal, and a
  pipe or a redirect gets every byte. (#208)
- A failed row of `jira attachment download --issue` shows the full error,
  the cause included. (#208)
- `jira attachment download <ID>` and `confluence attachment download <ID>`
  report the attachment ID and the file path, not the file name from the
  server, so control characters in that name do not reach the terminal. The
  rows of `--issue` and `--page` remove control characters from the ID and the
  error. (#208)
- Both download commands remove zero-width and bidirectional format
  characters from a file name from the server (`x\u202Egnp.exe` showed as
  `xexe.png`), and do not name a file `-`. (#208)

### Fixed

- `jira attachment download --issue` gave two attachments whose names differ
  only in case (`Report.pdf` and `report.pdf`) the same path. On macOS and
  Windows that is one file, so the second failed, or with `--force` replaced
  the first. The second now gets its ID as a prefix. (#208)

### Security

- Update `url` to 2.5.9 to correct RUSTSEC-2026-0592, a stack overflow in
  `Url::origin()` on nested `blob:` URLs. `form_urlencoded` moves to 1.2.3 with
  it. (#206)
- Update `serde_json` to 1.0.157 to correct RUSTSEC-2026-0649 (a `RawValue`
  read from a map skipped the JSON check), RUSTSEC-2026-0650 (a stack overflow
  when a `Value` is parsed from untrusted input) and RUSTSEC-2026-0659 (a
  non-UTF-8 error message for a `bool` map key). (#208)

## [0.14.1] - 2026-11-21

Release 0.14.0 was published on crates.io only. Its release workflow could not
run the two macOS build jobs, so 0.14.0 has no GitHub Release, no binaries, no
installer and no Homebrew formula. Release 0.14.1 has the same code as 0.14.0,
with the corrected release workflow. For the changes since 0.13.0, read the
0.14.0 section of
[CHANGELOG.md](https://github.com/omar16100/atlassian-cli/blob/main/CHANGELOG.md).

### Fixed

- The release workflow builds the two macOS targets on the `macos-15` runner.
  GitHub no longer runs the `macos-14` image that the workflow used, and it
  cancelled the two macOS jobs of the 0.14.0 release before their first step.
  (#202)

## [0.14.0] - 2026-11-21

This release changes output and errors that scripts can see. Each such entry
starts with **Behaviour change**. The entries of the API crate that can break a
caller start with **Breaking** or name the new enum variant.

### Added

- `jira user search <query>` (alias `jira users search`) lists the users that
  match a display name or an email address. The output keys are `account_id`,
  `display_name`, `email`, `account_type` and `active`. `email` is empty
  (`null` in JSON) when Jira does not return it. (#188)
- `jira issue update --assignee <account ID | email | me>` sets the assignee in
  the same request as the other fields. `--field assignee=...` with
  `--assignee` is an error. (#188)
- `me` and `@me` (upper or lower case) give the current user in `--assignee` of
  `jira issue create`, `update`, `assign` and `jira bulk assign`, in
  `jira issue watchers add` and `remove`, and in the `assignee` of a
  `jira bulk import` row. (#188)
- **Behaviour change:** `bb commit browse --path <file>` prints the content of the file to stdout, with
  the bytes unchanged and no added newline, for every `--format`. Before, a file
  path failed with "Invalid response format". `--output <file>` (`-o`) writes the
  content to a file and does not replace an existing file without `--force`. A
  directory path and the repository root list as before, with the same output
  keys. A `--commit` that is a branch or tag name with `/` now works: the command
  resolves it to a commit hash through the refs endpoint. Scripts can see these
  differences:
  - A path or revision that does not exist gives a new error text that names the
    path and the revision and has the message from Bitbucket. The context text
    of the other errors of this command changed also.
  - `%`, `?` and `#` in `--path` and `--commit` are sent as literal characters.
    A value that is already percent-encoded (`a%20b`) and a query suffix such as
    `src/?pagelen=100` do not work as before.
  - A `--path` with an empty, `.` or `..` segment is refused before a request is
    sent. A trailing `/` is removed.
  - A `--commit` with a leading or trailing `/`, or a `.` or `..` component, is
    refused.
  - A workspace or repository value with `/` is refused.
  - A directory path sends one more request (`?format=meta`). A `--commit` with
    `/` sends one more request for the branch, and one more for the tag if the
    branch does not exist. A path that gives a 404 sends one more request.
  - A closed pipe on stdout (`| head -1`) in file mode is not an error. (#187)
- `bitbucket pr comments` reports `resolved` and `deleted` for each comment.
  `resolved` is the state of the comment's thread, so replies in a resolved
  thread report it too. A deleted comment, which Bitbucket returns with empty
  content, can now be told apart from an empty one. The table output has the
  two new columns. Implemented by Tanner Bennett. (#183, #199)
- `bitbucket pr comments --unresolved` hides every comment in a resolved
  thread, replies included. Implemented by Tanner Bennett. (#183, #199)
- `--help` of `bb pr get`, `bb pr list`, `bb pipeline get`, `bb pipeline list`
  and `bb pipeline steps` lists the keys of the JSON and YAML output, with the
  type of each key. The output is flat (`source`, `destination`, `author` and
  `state` are strings, not objects as in the Bitbucket REST API), and the help
  now says so and names the `bitbucket api` path for the API response. (#186)
- `bb pipeline list`, `get`, `latest` and `watch` have a new key `commit_hash`
  in JSON and YAML output: the full commit hash. `commit` still has the first 7
  characters. The table, markdown and CSV formats are unchanged. (#186)
- `jira issue comment` and `jira issue link` are aliases of `jira issue comments`
  and `jira issue links`. (#185)

### Changed

- **Breaking for callers of the API crate:** the field
  `RateLimitInfo::reset_at` is now `Option<std::time::SystemTime>`. It was
  `Option<chrono::DateTime<chrono::Utc>>`. This is a part of the `chrono`
  removal. (#198)
- **Behaviour change:** The clock in `bb pipeline watch --log` lines can show UTC when `TZ` has a zone
  name that the machine cannot resolve. Before, the system zone was used in
  that case. (#198)
- **Behaviour change:** A relative time expression for `bb pipeline list --since` or `--before` that
  gives a time before the year -9999, such as `5000000d`, is now an error.
  Before, it gave a timestamp with a negative year, and a larger value caused a
  panic. All other time expressions give the same output as before. (#198)
- The API crate has a new variant `ApiError::BodyReadFailed` for a response
  body that does not arrive in full. A caller of the crate that matches
  `ApiError` with no wildcard arm must add it. (#196)
- **Behaviour change:** A successful command no longer writes log lines to stderr. The default log
  level is now `warn` (it was `info`), so lines such as
  `INFO Issue created successfully` no longer appear in output captured with
  `2>&1`, where they broke JSON parsing. Warnings (truncated lists, retries,
  rate limit waits) still go to stderr, and so do the "Found N" and "Listing
  only" messages of the bulk commands. `RUST_LOG=info` and `--debug` show the
  log lines again. Scripts that read the `INFO` lines, including the per-item
  lines of the bulk commands and "Rate limit usage high" (now `info`), must set
  `RUST_LOG=info`. (#184)
- **Behaviour change:** `auth login` and `auth logout` print their result on stdout (a result object
  in the machine formats), because the log line was their only output. The
  token prompt of `auth login` now goes to stderr. (#184)
- **Behaviour change:** An empty `auth list`, `bamboo project list`, `confluence search` or
  `opsgenie alert list`, `recipients`, `logs` or `notes` prints its "No ... found"
  message in the table and markdown formats. Before, the message was a log line
  and the table was `[]`. The machine formats still print `[]`. (#184)
- **Behaviour change:** `--help` prints the global options (`--profile`, `--config`, `--config-dir`,
  `--format`, `--envelope`, `--debug`) below a `Global options:` heading, after
  the options of the command. Before, they were mixed into the option list of
  each command. Scripts that parse help text see the new section. (#185)

### Fixed

- `bb pipeline logs` failed at times on a large log with "error decoding
  response body", and printed nothing. A download is now tried again (three
  tries in total) when its body stops: the connection closes, or no data comes
  for 30 seconds. It has 300 seconds for the full request, where it had 30.
  This applies to `bb pipeline logs`, the Jira and Confluence attachment
  downloads, the Bamboo log and artifact commands and the Opsgenie schedule
  export. When each try fails, the error text is "Failed to read the response
  body", where it was "Invalid response format". Ordinary API calls keep the
  limit of 30 seconds. (#196)
- **Behaviour change:** `confluence page add-restriction` sends the request body that the Confluence
  REST specification requires: a `results` array, `accountId` for a user and
  `id` for a group. Before, the server refused the body with "Required request
  body is missing". `--subject-id` for a group is the group ID, not the group
  name. `--operation` accepts only `read` or `update` and `--subject-type`
  accepts only `user` or `group`. The values are case-sensitive, `--help` shows
  them, and other values are refused before a request is sent, with a usage
  error and exit code 2. An empty or blank `--subject-id` is refused before a
  request is sent, and spaces at the two ends of the value are removed. The
  change is verified against the specification and a mock server, not against a
  live site. (#194)
- **Behaviour change:** `confluence page remove-restriction` removes only the user or the group that
  you name, for the operation that you name. Before, it sent
  `DELETE /wiki/rest/api/content/{id}/restriction`, which the Confluence REST
  specification describes as the request that removes all restrictions of the
  content. It now sends the `byOperation` request for one user (`accountId`) or
  one group. `--subject-id` for a group is the group ID, not the group name:
  the specification has no restriction endpoint that takes a group name, so a
  name is sent as an ID, which is not expected to work. `--operation` accepts only
  `read` or `update` and `--subject-type` accepts only `user` or `group`. The
  values are case-sensitive, `--help` shows them, and other values are refused
  before a request is sent, with a usage error and exit code 2. An empty or
  blank `--subject-id` is refused before a request is sent, and spaces at the
  two ends of the value are removed. The change is verified against the
  specification and a mock server, not against a live site. (#195)
- **Behaviour change:** `confluence space list`, `page list` and `blog list` accept a `--limit` above
  250. Before, the value was sent as the page size of one request and the server
  refused it. `--limit` is now a total: the page size is clamped to 250 and the
  commands follow the next pages. `--limit 0` returns all results, within the
  request safety budget. Without `--limit` the commands return 25 results, as
  before, and now send `limit=25`. When more results exist than the commands
  show, a warning goes to stderr, also for an explicit small `--limit`. Stdout
  and the output keys do not change. `blog list` no longer fails when a blog
  post has a null title or status: the value is empty in the output. (#193)
- **Behaviour change:** `confluence page get`, `page update` and `page publish` explain a 404. When
  the ID is a folder, the hint names `confluence folder get <id>`. For other IDs
  the hint names the probable causes (wrong ID, no permission, or not a page).
  Only a 404 causes one more request, to the folder endpoint. The `Error:` line
  and the exit code do not change, only the `Hint:` line on stderr does.
  `page get` now refuses an ID that is empty, `.`, `..` or contains `/` before it
  sends a request. `page get` now percent-encodes the ID, so a value such as
  `123?version=2` is one literal path segment and no longer reaches the query
  string. (#192)
- **Behaviour change:** An email address now gets its account ID from the Jira user search in
  `--assignee` of `jira issue create`, `jira issue assign` and
  `jira bulk assign`, in the user argument of `jira issue watchers add` and
  `remove`, and in the `assignee` of each `jira bulk import` row. Before, the
  CLI sent the email address as the account ID and Jira answered "Please select
  a valid user". No match, or more than one match, is an error that names the
  matches, and the command changes nothing. One result that shows a different
  email address is an error too, because the search matches the start of an
  email address. `jira bulk import` looks up all rows before it creates the
  first issue. Scripts can see these changes: for an email address or `me`,
  the result text of `jira issue assign` and the watcher commands, and the
  `assignee` column of the `jira bulk assign` list, show the account ID.
  `jira bulk assign` makes the lookup in list mode too, so an unknown email
  address fails before the list. A user value that is empty or only spaces is
  an error before a request. All other values with no `@` go to Jira unchanged,
  as before. (#188)
- **Behaviour change:** `--repo` works on every Bitbucket command that takes a repository: `bb pr`,
  `bb branch`, `bb commit`, `bb webhook`, `bb ssh-key`, `bb permission`, `bb repo`
  and `bb bulk delete-branches`. Before, `bb pr get --repo web_app 42` failed with
  "unexpected argument '--repo'". The repository can be the first argument (as
  before), `--repo`, or the Git remote of the current directory, with the rules of
  the pipeline commands. Commands that delete, that are not reversible, or that
  give access accept the argument or `--repo`, but do not read the Git remote:
  `branch delete`, `branch unprotect`, `webhook delete`, `ssh-key delete`,
  `permission revoke`, `repo delete`, `bulk delete-branches`, `pr merge`,
  `pr decline`, `repo update`, `permission grant` and `ssh-key add`. `repo create`
  has the same rule. A script can see these differences:
  - `--repo` together with a different repository as the argument is now the error
    `Repository given twice`. Before, `bb --repo other pr get web_app 42` used the
    argument. A wrapper that always adds `--repo <default>` fails when its caller
    also gives a repository.
  - In a checkout, a command with one value reads the value as the argument after
    the repository. `bb branch get web_app` reads `web_app` as the branch, and
    `bb branch create web_app --from main` creates the branch `web_app` in the
    repository of the Git remote. Before, the two commands were usage errors for a
    missing branch name.
  - A missing repository is the error `Repository required for '<command>'` with
    exit code 1, not a usage error with exit code 2. The same is true for a missing
    argument after the repository (`Missing argument: expected [REPO] <PR_ID>.`) and
    for a pull request ID, comment ID or restriction ID that is not a number
    (`Invalid PR_ID ...`). (#189)
- **Behaviour change:** `auth logout` fails when it cannot read or write a credentials file. Before,
  it reported success and the token could stay on disk. It also removes the
  token from a legacy plaintext credentials file in each case. (#184)
- `bb pr list --limit 0` and each `--limit` above 50 failed with "Invalid
  pagelen". The pull request list of Bitbucket accepts a page size of 50 at
  most. The command now asks for pages of 50 at most and follows the next
  pages, so `--limit 0` returns all pull requests. (#191)

### Security

- Remove the unmaintained `chrono` crate (RUSTSEC-2026-0543). The CLI now uses
  `jiff` 1.0, and the API crate uses the standard library. The advisory check
  no longer ignores RUSTSEC-2026-0543. (#198)
- Update `pulldown-cmark` to 0.13.6 to correct RUSTSEC-2026-0433 (quadratic
  parsing of nested image wikilinks). Update `rustix` to 1.1.6 to correct
  RUSTSEC-2026-0486 (unsound xattr functions). Update `hyper` to 1.12.0, which
  no longer depends on the unmaintained `pin-utils` (RUSTSEC-2026-0441).
  `rpassword` moves to 7.5.5 and `want` to 0.3.2. (#190)

## [0.13.0] - 2026-10-28

### Added

- The API crate exposes `ConfluencePage<T>` and `ConfluenceLinks` for Confluence
  pagination. (#173)
- The API crate exposes `encode_path_segment` and `ApiError::InvalidIdentifier`
  for request path identifiers. (#178)

### Security

- Update `ctutils` to 0.4.4 to correct RUSTSEC-2026-0385. Update
  `rustls-webpki` to 0.103.16 to correct RUSTSEC-2026-0382. (#179)

- Identifiers passed to write and delete commands are now percent-encoded in
  every product (Bitbucket, Jira, Confluence, JSM, Opsgenie and Bamboo), so a
  value containing `?` or `/` can no longer change which resource a request
  targets. A value that cannot be a single path segment (empty, `.`, `..` or one
  containing `/`) is refused with an error before the write request is sent. This
  includes the Jira and Confluence attachment uploads, which do not go through
  the central path check, and `opsgenie heartbeat get`, where a name ending in
  `/ping` reached the ping endpoint. Bitbucket workspace and repository names
  detected from git remotes are validated and ignored when they use characters
  outside the Bitbucket name set, or when the remote URL has a query, a
  fragment or a dot segment. (#178)

### Changed

- **Breaking:** `confluence bulk delete` now only lists the matching pages (ID
  and title) and deletes nothing unless it gets `--execute`. With `--execute`
  it asks you to type the number of matched pages, and without a terminal it
  refuses instead of deleting. Scripts that relied on the old behaviour must now
  pass `--execute --yes`. `--yes` only skips the typed confirmation and has no
  effect without `--execute`. `--dry-run` is hidden and deprecated: it behaves
  like the new default and is rejected together with `--execute`. Deleted pages
  go to the Confluence trash, and a run covers at most the first 1000 matches.
  (#176)

- **Breaking:** `jira bulk transition`, `jira bulk assign` and `jira bulk label` no
  longer change issues as soon as they run. They list the matching issues by default
  (for `transition`, with the transition and target status each issue would get).
  `--execute` applies the change, after you type the number of matching issues, or
  pass `--yes` to skip the prompt. Without a terminal and without `--yes`,
  `--execute` refuses. Scripts must now pass `--execute --yes`. `--dry-run` is
  hidden and deprecated: it still lists only and cannot be combined with
  `--execute`. `--labels` is now required and needs at least one non-empty label
  for every action, so `jira bulk label --action set` without labels, which cleared
  all labels on every match, is rejected. `remove` is unchanged and can still empty
  the labels of an issue by removing all of them. (#177)

### Fixed

- `jira bulk transition` resolves the transition per issue. Before, the transition
  ID found on the first matching issue was sent to every issue, so issues from other
  workflows could be moved with a different transition or fail. A name is matched on
  each issue. An ID is applied only where it has the same name as on the first
  issue. An issue that does not offer the transition, or where the name matches more
  than one transition (for example `Done` and `DONE`), is reported with its key and
  left unchanged, the other issues are still processed, and the command exits with
  an error. Pass the transition ID to choose between transitions with the same
  name. (#177)

- Confluence `search cql`, `text`, `in-space`, and `params` follow additional
  result pages. `--limit` now applies to the full result set, and incomplete
  results produce a warning instead of silently stopping at one page. (#173)

## [0.12.0] - 2026-10-16

One feature, from a user report: Jira comments can be restricted to a project
role or a group, and editing a restricted comment no longer republishes it.

### Added

- `jira issue comments add` and `jira issue comments update` take
  `--visibility-role <ROLE>` or `--visibility-group <GROUP>`, which restrict the
  comment to a project role or a group. `add` without a flag is unchanged: Jira
  publishes the comment to everyone who can see the issue. `update` without a
  flag now reads the comment first and keeps its current restriction, because
  Jira replaces visibility on every update; before, editing a restricted comment
  through the CLI republished it. `update --visibility-public` removes a
  restriction. The flags are mutually exclusive. Reported and first implemented
  by Kim Kennof. (#157, #170)

## [0.11.0] - 2026-10-16

A dependency release. Commands, output formats and the TLS backend are
unchanged. Retry delays now come from the crate's own generator: the same
policy, with arithmetic that can differ from the old `backoff` crate by a
nanosecond. The `atlassian-cli-api` library gains `RetryConfig::delays()` and
the `query` module and deprecates `RetryConfig::backoff()`. The workspace sheds
the unused rustls stack, the deprecated `serde_yaml`, `urlencoding` and nine
unused declarations. The `aarch64-apple-darwin` release binary measured 25.2 MB
before this work and 21.9 MB after the TLS change.

### Added

- `RetryConfig::delays()` and `RetryDelays` in `atlassian-cli-api`: the
  exponential delay generator the client uses between attempts. (#165)
- `query::encode_query_component` in `atlassian-cli-api`: percent-encodes a
  query string key or value with the RFC 3986 unreserved set, the same output
  the removed `urlencoding` crate produced. (#166)

### Deprecated

- `RetryConfig::backoff()` in `atlassian-cli-api` is deprecated. Use
  `RetryConfig::delays()`, which the client now uses internally: the same
  retry policy (first interval, growth, cap, plus or minus 10% jitter) with
  its own arithmetic, so individual delays can differ by a nanosecond. The
  method and the unmaintained `backoff` dependency are removed in the next
  breaking release. (#165)

### Security

- Replaced `serde_yaml` (deprecated, on the unmaintained `unsafe-libyaml`,
  RUSTSEC-2024-0449) with `yaml_serde`, the same code base continued by the
  YAML organization on `libyaml-rs`. The serializer and the emitter are the
  same code, so YAML output does not change; golden tests pin the output text
  for the tested values, and the shipped example config parses. (#167)

- Bumped `rustls` from 0.23.45 to 0.23.46, which closes RUSTSEC-2026-0346,
  RUSTSEC-2026-0347, RUSTSEC-2026-0348 and RUSTSEC-2026-0349 (TLS secret
  exposure through `Debug`, ECH rejection data leak, unbounded Brotli
  certificate decompression, and a key exchange downgrade). (#160)

## [0.10.0] - 2026-09-28

Fixes the six items from a user report that were still open on 0.9.3. Several
defaults change in ways scripts can see: commands that return a single object
print a table rather than JSON in table mode, pipeline JSON carries plain values,
and pipeline status exit codes gain 3 and exit 1 for an unknown status. See
Changed.

### Added

- Pipeline commands take the repository as an argument: `bb pipeline list
  <repo>`, `pipeline get <repo> <build>`, `pipeline logs <repo> <build> [<step>]`,
  and likewise for `latest`, `trigger`, `stop`, `watch`, `steps`, `status` and
  `rerun`. `--repo` and the git remote still work; a repository argument that
  disagrees with `--repo` is an error (#153).
- `bb pr update --reviewers` replaces a pull request's reviewers (account UUIDs,
  comma-separated; an empty value removes them all) (#153).
- `bb pipeline get` on a paused build, and `pipeline list --steps`, report
  `pending_manual_steps` (#153).

### Changed

- A pipeline waiting on a manual step reports `PAUSED` instead of `IN_PROGRESS`.
  `pipeline watch` and `pipeline status --wait` stop there and exit 3, where they
  used to poll until `--timeout` or forever; `watch --on-complete` runs with
  `PIPELINE_STATUS=PAUSED`. An unrecognised pipeline status exits 1 instead of 0
  (#153).
- Pipeline output in JSON, YAML, CSV and quiet carries plain values: `state`
  without an icon, `build_number` as a number (also from `pipeline trigger` and
  `rerun`), and `null` instead of `""` for a missing `completed`, `created`,
  `commit`, `ref_name` or `target_type`. Step triggers read `MANUAL` and
  `AUTOMATIC` instead of `pipeline_step_trigger_manual`. Markdown output no
  longer carries ANSI colour (#153).
- In table mode, the default, a command that returns a single object prints a
  `field | value` table instead of JSON, with lists such as a pull request's
  reviewers as a table below; `bb pr get` shows its reviewers as a result. This
  covers the `get`, `create` and `update` commands across products. `jira
  workflow export` without `--output` and `confluence folder get` still print
  JSON. Scripts that parsed the default output should pass `-f json` (#153).
- `bb pr update` and `bb pr reviewers --add` send the title, description and
  reviewers together, each from the change or the current pull request, so an
  edit no longer risks resetting a field it did not name. Typed reviewers must be
  account UUIDs: a name is rejected before any request instead of being sent as
  `{name}`, and the pull request's author is refused. `pr update` with nothing to
  change is an error (#153).

### Fixed

- `--debug` logs each request and response on stderr: method, URL, status,
  elapsed time, and the body of an error response (including a 404's, which was
  discarded). It is accepted after the subcommand, and wins over `RUST_LOG`. It
  previously printed nothing extra. Tokens, headers and request bodies are never
  logged, and secret-named query parameters and JSON fields in error bodies are
  redacted (#153).
- `bb pipeline logs --failed-only` and `pipeline rerun --pr --failed-only`
  recognise failed steps. They read a step's `state.name`, which is `COMPLETED`
  for every finished step, so the first never matched and the second never
  reran (#153).
- `bb pr reviewers --add` no longer drops the pull request's description from the
  update it sends (#153).
- `bb pipeline logs` with filters that match no step printed a sentence on
  stdout in every format; `-f json` and `-f yaml` now get an empty list, and
  quiet and CSV print nothing (#153).

## [0.9.3] - 2026-09-27

### Changed

- `jira bulk export`, `jira audit export` and `confluence bulk export` take the
  file format as `--export-format json|csv` (case-insensitive). Their own
  `--format` option has not worked since 0.2.5 (see Fixed). Without
  `--export-format`, a global `--format json` or `--format csv` picks the file
  format, so command lines such as `--output issues.json --format json` behave
  as they did before 0.2.5; any other `--format` value (`table`, `yaml`,
  `markdown`, `quiet`) writes JSON, the previous default. Where the command
  renders its summary through the global `--format` (`confluence bulk export`),
  it still does (#146).
- Building from source with `OPENSSL_NO_VENDOR=1`, which links the system
  OpenSSL instead of the vendored copy, now needs OpenSSL 1.1.0 or newer; 1.0.2
  was accepted before. Release binaries and default builds are unaffected
  (#148).

### Fixed

- `jira bulk export`, `jira audit export` and `confluence bulk export` panicked
  on every run ("Mismatch between definition and access of `format`") before
  sending a request, ever since 0.2.5 made `--format` a global option. Their
  local `format` argument shared the global's id with a different type (#146).

### Security

- Bumped `openssl` 0.10.75 to 0.10.81 and `openssl-sys` 0.9.111 to 0.9.117,
  closing GHSA-phqj-4mhp-q6mq, GHSA-xv59-967r-8726, GHSA-xp3w-r5p5-63rr,
  GHSA-pqf5-4pqq-29f5, GHSA-xmgf-hq76-4vx2, GHSA-8c75-8mhr-p7r9,
  GHSA-ghm9-cr32-g9qj and GHSA-hppc-g8h3-xhp3. The vendored OpenSSL used by
  Linux builds moves from 3.5.4 to 3.6.3 (`openssl-src` 300.6.1), the newest
  release `openssl-src` packages. macOS builds use the system Security framework
  and are unaffected (#148).

## [0.9.2] - 2026-09-17

### Added

- This changelog, covering every release from 0.1.0 onwards. GitHub Releases now
  carry the matching section as their release notes: cargo-dist reads the
  version's section out of this file and passes it to `gh release create`, so no
  workflow change was needed (#142, closes #138).
- `AGENTS.md` at the repository root: workspace layout, the commands to run before
  committing, documentation conventions, and the release runbook, which was
  previously undocumented (#142).

### Fixed

- The internal path dependencies in `crates/cli/Cargo.toml` were still pinned to
  `0.9.0` after the 0.9.1 bump. They now track the workspace version (#142).
- `CONTRIBUTING.md` pointed at a `CLAUDE.md` that does not exist in this
  repository. It points at `AGENTS.md` now, and gained changelog and release
  sections (#142).

### Security

- rustls bumped to 0.23.45 for RUSTSEC-2026-0285, which let a peer send handshake
  messages in plaintext that should have been encrypted without rustls rejecting
  the connection. aws-lc-rs, aws-lc-sys and rustls-webpki came along with it
  (#142).

## [0.9.1] - 2026-09-12

### Changed

- Project site links retargeted to `atlassian-cli.pages.dev` across `Cargo.toml`,
  `README.md`, `SECURITY.md` and the docs (#139).

### Fixed

- The crates.io publish workflow is idempotent: it checks whether each crate
  version is already published and skips it, so a release that fails partway
  through can be rerun without manual surgery (#139).

## [0.9.0] - 2026-09-08

A hardening release, driven by 17 findings: 14 reported by a user, 3 found while
reviewing those. Several commands changed behaviour in ways that will be visible
in scripts.

### Added

- `bitbucket api` and `confluence api`: raw authenticated REST passthrough,
  matching the `jira api` command added in 0.5.0.
- A shared pagination primitive in `crates/api`, plus support for Jira's offset
  pagination.
- The list output envelope reports whether the result is complete, so a consumer
  can tell a full page from a truncated one.
- `--default-reviewers` on `bb pr create`.
- Reviewers are shown on `bb pr get`.
- Jira transitions are discoverable, and an issue can be moved by naming its
  destination status.
- 403 responses are enriched with the scopes the token actually carries.

### Changed

- Destructive Bitbucket commands share one confirmation standard: `repo delete`
  and the remaining unconfirmed deletes now prompt in the same way.
- `bb bulk archive-repos` no longer claims to archive repositories. It disables
  features, is named accordingly, and is gated behind an explicit flag.
- Help text and docs that understated what `bb bulk delete-branches` does were
  corrected.

### Fixed

- Lists that silently truncated now follow pagination: Bitbucket branch, repo,
  workspace, project, commit, webhook and ssh-key lists, and `jira project list`.
- `bb bulk delete-branches` could delete unmerged branches and, with a crafted
  ref name, the wrong ref entirely. Ref names are validated and path-encoded.
- Request paths are guarded at the client rather than at each call site, so a
  parameter cannot restructure the path it is interpolated into. The guard is
  derived from the URL parser rather than from a list of spellings.
- Bitbucket identifiers are percent-encoded rather than blacklisted, including
  every single-segment identifier and the commit revision.
- Two truncation-reporting bugs, and `--limit 0` is honoured.
- `-f`/`--format` is honoured on both `whoami` commands.
- `jira issue move --to-status` no longer guesses its way into terminal statuses.
- Bitbucket repository permission endpoints were wrong and have been corrected.

## [0.8.0] - 2026-09-07

### Added

- XDG-compliant config paths and a movable config directory via `--config-dir`,
  with migration from the legacy location and 0600/0700 permissions (#130).
- `--fields` on `jira issue get` and `jira issue search`: select fields by id or
  display name, rendered as ordered columns (#134).

### Fixed

- `auth whoami`, `auth test` and `auth status` dispatch the user-info endpoint on
  the profile's product instead of always asking Jira (#131).
- A base URL ending in `/wiki` no longer produces a doubled `/wiki/wiki` segment
  (#135).

## [0.7.2] - 2026-08-22

### Security

- `auth login --help` printed the API token passed on the command line. It no
  longer does (#126).

## [0.7.1] - 2026-08-22

### Fixed

- Joining a request path no longer discards a path component of the configured
  base URL, which broke installs served under a subpath (#125).

## [0.7.0] - 2026-08-22

### Added

- Inline pull request comments: `bb pr comment --path`, `--line` and `--side`,
  with a `location` column on `bb pr comments` (#121).
- `confluence` inline comments: list them and their thread replies (#123).

## [0.6.0] - 2026-08-20

### Added

- Reviewer approval status in `bb pr reviewers`, with `--all` (#103).
- Threaded Bitbucket PR comments (#109).
- `bb pr comment resolve` and `reopen` (#113).

### Changed

- `--profile` is a global flag, and `auth login` prompts for what it needs
  instead of failing (#117).

### Fixed

- Jira comments used a project-scoped route where an issue-scoped one was
  required; issue transitions and machine-readable empty lists were corrected in
  the same pass (#118).
- `bb pr reviewers --add` called the wrong endpoint (#104).
- Every example script now parses against the current CLI, with a regression test
  to keep it that way (#112).

### Security

- h2 bumped to 0.4.17 for RUSTSEC-2026-0258 (#116).

## [0.5.1] - 2026-08-10

### Fixed

- Documentation refresh for 0.5.0, a documentation index, and a repair of every
  broken example in the docs (#98).

## [0.5.0] - 2026-08-10

### Added

- `jira attachment`: list, get, download (single, to stdout, or bulk), upload and
  delete (#94).
- `jira api`: raw authenticated REST passthrough, with origin and redirect safety
  (#96).

### Removed

- The served website was removed from this repository and moved to its own
  (#88). Development docs stayed.

## [0.4.3] - 2026-07-13

### Added

- GFM tables in the markdown to ADF conversion used for Jira descriptions and
  comments.

### Fixed

- CSV output is quoted per RFC 4180, and newlines are escaped in markdown tables.
- Confluence attachment download URLs include the `/wiki` context path.
- Confluence comment timestamps are read from `version.createdAt`, footer
  comments missing `createdAt` are tolerated, and comment bodies are included.
- Tables nested inside list items and blockquotes degrade to paragraphs rather
  than producing invalid ADF.

### Security

- Vulnerable transitive dependencies bumped to clear the cargo-deny advisories.

## [0.4.2] - 2026-06-18

### Added

- `--sprint` on `jira issue create` and `update`, and the sprint is shown in
  `jira issue get` (#72).

## [0.4.1] - 2026-06-14

### Added

- Attachments are exposed in `jira issue get`, and `--full` on
  `jira issue comments list`.

### Fixed

- Attachment parsing tolerates the fields Jira omits, and markdown attachments
  are handled.

## [0.4.0] - 2026-06-12

### Added

- `confluence folder`: the v2 Folder API as a command group.
- Markdown is converted to ADF for Jira descriptions and comments.
- `--custom-pipeline` on `bb pipeline trigger`.

### Fixed

- Empty 2xx bodies are treated as success rather than as a parse failure, and
  Confluence list parsing was hardened.

### Security

- rustls-webpki and rand bumped to clear RustSec advisories. The unmaintained
  proc-macro-error2 was dropped by disabling tabled's default features.

## [0.3.3] - 2026-04-14

### Added

- Custom field support on `jira issue create`, `update` and bulk import, via
  `--field KEY=JSON_VALUE`, with discovery documentation. Collisions with the
  dedicated flags are rejected.

### Changed

- release-please was removed; releases are cut by cargo-dist alone.

### Security

- aws-lc-rs, aws-lc-sys and rustls-webpki bumped (RUSTSEC-2026-0049 among them).

## [0.3.2] - 2026-04-02

### Fixed

- Jira bulk search migrated to `/rest/api/3/search/jql` after the old endpoint
  was removed, with HTTP 410 handled explicitly.

## [0.3.1] - 2026-03-14

### Added

- `--timeout` and a `--log` mode on pipeline watch, a trigger column on steps,
  elapsed time, and scope-aware hints on 403 responses.

## [0.3.0] - 2026-03-14

### Added

- Bitbucket pipeline UX work: multi-remote detection, a `--pipeline` flag,
  `--wait`, `--on-complete` and `--envelope`.

## [0.2.9] - 2026-02-20

### Added

- Bitbucket bearer token authentication alongside app passwords, with
  deprecation notices on the older path.

## [0.2.8] - 2026-01-31

### Fixed

- Jira descriptions in ADF format are handled in `issue get` and `issue update`.

## [0.2.7] - 2026-01-31

### Added

- Pipeline variable and secret management commands.
- Automated crates.io publishing on release.

## [0.2.6] - 2026-01-31

### Fixed

- Authentication failures were silent on empty search results and on 403
  responses. They are reported now.

## [0.2.5] - 2026-01-27

### Changed

- `--output` was renamed to `--format`.

### Added

- Build number support in pipeline logs.

## [0.2.4] - 2026-01-25

### Fixed

- whoami updated to 2.0 and its changed `Result` API handled.

## [0.2.3] - 2026-01-19

### Changed

- UX improvements across the auth and pipeline commands.

## [0.2.2] - 2026-01-15

### Added

- JSM, Opsgenie and Bamboo command modules.

## [0.2.1] - 2025-12-26

### Fixed

- Confluence draft pages are published with the correct version.

### Changed

- A broad quality pass across the codebase.

## [0.2.0] - 2025-12-22

### Added

- `bb` as an alias for the `bitbucket` command group.

### Security

- Security hardening across all modules.

## [0.1.9] - 2025-12-17

### Added

- Pipeline enhancements: git context detection, a status command, rerun, and
  variables.

## [0.1.8] - 2025-12-15

### Added

- crates.io metadata on every crate, so the workspace can be published.
- A landing page for the project site.

## [0.1.7] - 2025-11-26

### Changed

- Keychain storage was removed in favour of file-only storage with 0600
  permissions.

## [0.1.6] - 2025-11-26

### Added

- `bitbucket whoami`, plus authentication improvements.

## [0.1.5] - 2025-11-26

### Fixed

- Keyring platform features enabled so tokens persist.

## [0.1.4] - 2025-11-26

### Fixed

- Bitbucket pipeline fixes.

## [0.1.3] - 2025-11-25

### Added

- A separate Bitbucket token, and authentication improvements (#3).

## [0.1.2] - 2025-11-20

### Added

- Query parameterisation for Jira and Confluence search (#2).

## [0.1.1] - 2025-11-20

### Added

- Multi-tier token lookup with an environment variable fallback (#1).
- Confluence integration tests and example scripts for all products.

## [0.1.0] - 2025-11-20

First release: a Rust CLI for Jira, Confluence and Bitbucket, distributed through
cargo-dist with a Homebrew tap and a shell installer.

[Unreleased]: https://github.com/omar16100/atlassian-cli/compare/v0.15.0...HEAD
[0.15.0]: https://github.com/omar16100/atlassian-cli/compare/v0.14.1...v0.15.0
[0.14.1]: https://github.com/omar16100/atlassian-cli/compare/v0.14.0...v0.14.1
[0.14.0]: https://github.com/omar16100/atlassian-cli/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/omar16100/atlassian-cli/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/omar16100/atlassian-cli/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/omar16100/atlassian-cli/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/omar16100/atlassian-cli/compare/v0.9.3...v0.10.0
[0.9.3]: https://github.com/omar16100/atlassian-cli/compare/v0.9.2...v0.9.3
[0.9.2]: https://github.com/omar16100/atlassian-cli/compare/v0.9.1...v0.9.2
[0.9.1]: https://github.com/omar16100/atlassian-cli/compare/v0.9.0...v0.9.1
[0.9.0]: https://github.com/omar16100/atlassian-cli/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/omar16100/atlassian-cli/compare/v0.7.2...v0.8.0
[0.7.2]: https://github.com/omar16100/atlassian-cli/compare/v0.7.1...v0.7.2
[0.7.1]: https://github.com/omar16100/atlassian-cli/compare/v0.7.0...v0.7.1
[0.7.0]: https://github.com/omar16100/atlassian-cli/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/omar16100/atlassian-cli/compare/v0.5.1...v0.6.0
[0.5.1]: https://github.com/omar16100/atlassian-cli/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/omar16100/atlassian-cli/compare/v0.4.3...v0.5.0
[0.4.3]: https://github.com/omar16100/atlassian-cli/compare/v0.4.2...v0.4.3
[0.4.2]: https://github.com/omar16100/atlassian-cli/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/omar16100/atlassian-cli/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/omar16100/atlassian-cli/compare/v0.3.3...v0.4.0
[0.3.3]: https://github.com/omar16100/atlassian-cli/compare/v0.3.2...v0.3.3
[0.3.2]: https://github.com/omar16100/atlassian-cli/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/omar16100/atlassian-cli/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/omar16100/atlassian-cli/compare/v0.2.9...v0.3.0
[0.2.9]: https://github.com/omar16100/atlassian-cli/compare/v0.2.8...v0.2.9
[0.2.8]: https://github.com/omar16100/atlassian-cli/compare/v0.2.7...v0.2.8
[0.2.7]: https://github.com/omar16100/atlassian-cli/compare/v0.2.6...v0.2.7
[0.2.6]: https://github.com/omar16100/atlassian-cli/compare/v0.2.5...v0.2.6
[0.2.5]: https://github.com/omar16100/atlassian-cli/compare/v0.2.4...v0.2.5
[0.2.4]: https://github.com/omar16100/atlassian-cli/compare/v0.2.3...v0.2.4
[0.2.3]: https://github.com/omar16100/atlassian-cli/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/omar16100/atlassian-cli/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/omar16100/atlassian-cli/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/omar16100/atlassian-cli/compare/v0.1.9...v0.2.0
[0.1.9]: https://github.com/omar16100/atlassian-cli/compare/v0.1.8...v0.1.9
[0.1.8]: https://github.com/omar16100/atlassian-cli/compare/v0.1.7...v0.1.8
[0.1.7]: https://github.com/omar16100/atlassian-cli/compare/v0.1.6...v0.1.7
[0.1.6]: https://github.com/omar16100/atlassian-cli/compare/v0.1.5...v0.1.6
[0.1.5]: https://github.com/omar16100/atlassian-cli/compare/v0.1.4...v0.1.5
[0.1.4]: https://github.com/omar16100/atlassian-cli/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/omar16100/atlassian-cli/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/omar16100/atlassian-cli/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/omar16100/atlassian-cli/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/omar16100/atlassian-cli/releases/tag/v0.1.0
