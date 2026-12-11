# Plan: issue #204, attachment download and api redirects

Status: in review in draft PR #208 on `fix/issue-204`.

## Context

Issue #204 has three points.

1. `jira api` and `confluence api` stop at the 302 or 303 of an attachment
   download endpoint, and the error shows only `HTTP 302 GET <path>`.
2. `confluence attachment download --output -` creates a file named `-`.
3. `confluence attachment download` has no default file name, no `--force` and
   no bulk download for a page, while `jira attachment download` has all three.

Community work:

- PR #205 (georghildebrand) implements points 2 and 3.
- PR #206 (georghildebrand) updates `url` to 2.5.9 for RUSTSEC-2026-0592.
- The Security workflow fails on `main`. A local `cargo audit` on 11 Dec 2026
  also finds RUSTSEC-2026-0649, RUSTSEC-2026-0650 and RUSTSEC-2026-0659 in
  `serde_json` 1.0.154. The CI run of 7 Dec 2026 found only RUSTSEC-2026-0592,
  so the `serde_json` advisories are newer. PR #206 alone does not make the
  audit pass.

## Findings from the review of PR #205

1. Path traversal through the attachment id. The fallback name is
   `attachment-<id>`, and a second attachment with the same title gets
   `<stem>-<id>.<ext>`. The id comes from the server with no filter, so an id
   such as `../../x` leaves the target directory. The Jira helpers filter the
   id for this reason.
2. A weaker file name filter than the Jira command. It does not remove the
   characters that Windows forbids, trailing dots and spaces, or reserved
   device names (`CON`), and it does not limit the name to 255 bytes.
3. The output ignores `--format`. The single download prints a plain line, and
   `--page` prints plain lines. Confluence `upload` and `delete` and the Jira
   download use `render_success` and `render_list`.
4. `--output` has no `-o` short flag. The Jira command has one.
5. `--output -` refuses a terminal. The Jira command does not.
6. Good parts to keep: `encode_path_segment` on both ids, `write_bytes` with
   `create_new`, all pages of the listing through `fetch_v2_list`, one failed
   file does not stop the others, case-insensitive duplicate detection, and
   nine end-to-end tests.

## Approach

Commits on `fix/issue-204`, from `origin/main` 2051d28:

1. Cherry-pick the two commits of PR #206 (author georghildebrand).
2. Update `serde_json` to 1.0.157 for the three new advisories.
3. Cherry-pick the two commits of PR #205 (author georghildebrand).
4. Move the Jira file name helpers to a shared module,
   `crates/cli/src/commands/attachment_download.rs`: `safe_filename`,
   `unique_download_name`, the output target choice, the stdout writer and the
   download row. Both commands use this module. The duplicate check ignores
   case, from PR #205. This also changes the Jira command: before, two Jira
   attachments `A.png` and `a.png` got the same path on macOS and Windows.
5. Confluence download uses the shared module: filtered ids, the Jira naming
   for duplicates (`<id>-<name>`), `render_success` and `render_list`, and
   `-o`.
6. The stdout writer refuses a terminal for both commands. A server-supplied
   file can contain terminal escape sequences, and `api` already refuses
   binary output to a terminal.
7. Point 1: a clearer error for a stopped redirect (see the decision below).
8. Documents: CHANGELOG, root `todo.md`, `docs/c4model.md`, a feature document,
   and `docs/index.md`.

## Decision on point 1

`api` must not follow a redirect to another host. `request_raw` sends a method,
a body and `-H` headers that the user chose. reqwest removes `Authorization`
on a cross-host redirect, but a 307 or 308 sends the body again, and custom
headers stay. The reporter agreed to this in the issue.

Most of point 1 exists already:

- `-i/--include` prints the status and all headers, `Location` included, on
  stderr.
- A redirect on the same site is followed.
- A binary body goes to a stdout that is not a terminal with the bytes
  unchanged.

The gap is the error. Change: for a 3xx with a `Location` header, the error
names the target with no query, fragment or user information, and the hint
tells the user about `-i` and the typed command. The query is removed because
the Atlassian media URL carries a token in its query, and users paste error
output into bug reports. The hint names `jira attachment download <ID>` for
`/rest/api/{2,3}/attachment/content/<ID>`, and
`confluence attachment download <ID>` for
`/wiki/rest/api/content/<PAGE>/child/attachment/<ID>/download`. The
`confluence api` help gets the redirect sentence that `jira api` has.

## Verification

- Unit tests for the shared helpers (moved Jira tests, plus id filtering and
  case-insensitive duplicates) and for the redirect message.
- End-to-end tests with `wiremock`: the nine tests of PR #205, a hostile id,
  `--format json` for `--page`, `-o`, `<ID> --dir` refused, and a cross-origin
  302 on `confluence api` with no request to the second server.
- `make pre-commit`, `make test`, `cargo audit`, and the four `cargo deny`
  checks of the Security workflow.
- No live Atlassian calls.

## Deviations after the plan review (codex)

- The Jira `--output -` refuses only binary content for a terminal, with the
  rule of `api`, not every output. The review asked to keep Jira as it was. A
  refusal of binary only keeps text output, and one rule for `api` and both
  downloads is easier to explain.
- `--page` fails when the listing stops before its end (50 requests, or an
  empty page with a next link). `fetch_v2_list_with_state` returns that
  state.
- `-i` still prints the full `Location`. The review asked to redact it, but
  `-i` is the request for the raw headers, and the issue reporter needs that
  value. The default error removes the query.
- `--force` through a symbolic link at the target is not changed here. It is
  a behaviour of the shared `write_bytes` for every command. It is a follow-up.
- PR #205 let `download <ID> --dir x` through: clap does not enforce
  `requires = "page"` when the id is present. `--dir` now conflicts with the
  id.

## Progress

- 11 Dec 2026: plan written. Audit reproduced on `main`.
- 11 Dec 2026: #206 and #205 cherry-picked, `serde_json` 1.0.157 committed.
  `cargo audit` and `cargo deny check advisories` pass.
- 11 Dec 2026: shared module, Confluence fixes, api redirect error, docs.
  `make pre-commit`: 1473 passed, 0 failed, 1 ignored.
- 11 Dec 2026: codex code review. No high finding. Medium: a send error in a
  row could show the signed redirect URL. Not reproduced: reqwest 0.13 names
  the first URL in a send error, and body errors already drop the URL. A
  guard test is in `download_tests.rs`. Medium: the raw server title in the
  success message. Fixed for both commands. Low: `#PR_NUMBER` in the
  changelog, replaced after the pull request is open.
- 11 Dec 2026: draft PR #208 opened. Changelog cites #208.
- 11 Dec 2026: Fable review of #208 (owner request). No blocking issue.
  Fixed: control characters in the `id` and `status` of rows, bidi and
  zero-width characters in file names, a file named `-`, a generated name of
  256 bytes, one long changelog line. Not changed: Unicode normalisation (a
  documented limitation), and the base of a relative `Location` (a stopped
  redirect always has an absolute one).
