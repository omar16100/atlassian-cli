# Attachment download for Confluence, and the api redirect error

Status: in review in draft PR #208 on `fix/issue-204` (issue #204, from PR #205
and PR #206 by georghildebrand).

## Problem

Issue #204 reported three gaps.

1. `jira api` and `confluence api` stopped at the 302 or 303 of an attachment
   download endpoint. The error was only `HTTP 302 GET <path>`, so the user did
   not know why, or what to use in its place.
2. `confluence attachment download <ID> --output -` created a file named `-`.
3. `confluence attachment download` had no default file name, no `--force`
   and no bulk download for a page. `jira attachment download` had all three.

## Commands

```bash
confluence attachment download att10001                     # -> ./<attachment title>
confluence attachment download att10001 -o ./logo.png
confluence attachment download att10001 -o - | file -        # bytes to stdout
confluence attachment download --page 12345 --dir ./attachments
confluence attachment download --page 12345 --format json    # one JSON row for each attachment
```

## Design notes

**One set of rules for two commands.** The file name helpers of
`jira attachment download` moved to `crates/cli/src/commands/attachment_download.rs`,
and both commands use them:

- `safe_filename` keeps the last path component of the server name, removes
  control characters and the characters that Windows forbids, removes trailing
  dots and spaces, changes a reserved device name (`CON` to `CON_`), and keeps
  the name within 255 bytes. An empty result gives `attachment-<id>`.
- The id is filtered (letters, digits, `-` and `_`) before it goes into a
  file name. PR #205 used the raw id, so an empty title with the id `../../x`
  gave the path `attachment-../../x`.
- `UsedNames` gives a second attachment with the same name its id as a prefix
  (`att2-logo.png`), then a counter. The comparison ignores case, because
  `Logo.png` and `logo.png` are one file on the default file systems of macOS
  and Windows. This came from PR #205, and it also corrects the Jira command:
  before, its second file failed, or with `--force` replaced the first.
- `write_stdout` refuses binary content for a terminal, with the rule of
  `api` (`common::looks_binary`). Text still goes to the terminal. A pipe or a
  redirect gets every byte.

**Confluence specifics.** The single download reads the attachment metadata
first, because the `downloadLink` comes from it. The bytes come through
`ApiClient::get_bytes`, which follows the redirect to the media host and
removes `Authorization` on that hop. `--page` reads every page of
`/wiki/api/v2/pages/<ID>/attachments` through `fetch_v2_list_with_state`. If
the listing stops before its end (request budget, or an empty page with a next
link), the listed files are written and the command exits 1. Each attachment
field is optional, so one attachment with no `downloadLink` fails only its own
row. `--dir` conflicts with an attachment id: with `requires` alone, clap
ignored `download <ID> --dir x`.

**Output.** A file download prints through `render_success`, and `--page`
prints one row for each attachment through `render_list`, as the Jira command
does. So `--format json`, `yaml`, `csv` and `quiet` apply. PR #205 printed
plain lines.

**The api redirect.** `api` still does not follow a redirect to another site.
`request_raw` sends the method, the body and the `-H` headers that the user
chose. reqwest removes `Authorization` on a cross-host redirect, but a 307 or
308 sends the body again, and custom headers stay. The reporter agreed with
this in the issue. These parts of the request in the issue were already in
place: `-i` prints the status and the headers, a redirect on the same site is
followed, and a binary body goes to a stdout that is not a terminal with the
bytes unchanged.

The change is the error. For a 301, 302, 303, 307 or 308 with a `Location`
header, the error names the target, and the hint names the typed command and
`-i`:

```text
Hint: `api` follows a redirect only inside the profile's site, so it does not send the credentials, headers or body to another host. To download the attachment, use `confluence attachment download att456`. To see the full Location header, add -i. The header can contain a short-lived access token.
Error: HTTP 302 GET /wiki/rest/api/content/123/child/attachment/att456/download: the redirect to https://media.example.com/file/abc/binary (query not shown) was not followed
```

The example host is a placeholder. The shown target has no query, fragment
or user information, because the redirect target carries its own access token
(see the module comment of `jira/attachments.rs`), and users paste error output
into bug reports. `-i` still prints the full header, because the user asks
for the raw headers there. The typed command is named for
`/rest/api/<v>/attachment/content/<ID>` and
`/wiki/rest/api/content/<PAGE>/child/attachment/<ID>/download`, with the id
only when it is a plain id. Other attachment paths get the command with
`<ATTACHMENT_ID>`. The `confluence api` help now has the redirect sentence of
`jira api`.

## Behaviour changes

- `confluence attachment download` does not overwrite an existing file without
  `--force` (from PR #205).
- `jira attachment download --output -` refuses binary content for a terminal.
- A failed row of `jira attachment download --issue` shows the full error
  chain, the cause included.
- The success message of a single download names the attachment ID and the
  file path, not the server file name, so control characters in that name do
  not reach the terminal.
- The rows of `--issue` and `--page` remove control characters and invisible
  format characters from the ID and the error text (`printable`).
- `safe_filename` also removes zero-width and bidirectional format characters
  (`x\u202Egnp.exe` showed as `xexe.png`), and gives the fallback name for a
  name of `-`. A generated name drops an extension that leaves no room for the
  counter, so it stays within 255 bytes.

## Limitations

- `--force` writes through a symbolic link that is already at the target path
  (`common::write_bytes` uses `File::create`). This is not new, and it applies
  to every command that uses `write_bytes`. It is a follow-up.
- The case check uses Unicode lowercase only. Two names that differ only in
  Unicode normalisation (composed and decomposed `é`) are one file on APFS and
  still get the same path. Without `--force` the second write fails, so no
  file is lost.
- The redirect hint knows the attachment paths of Jira and Confluence only.
  A Bitbucket download gets the general hint.
- No test ran against a live Atlassian site. The tests use `wiremock`.

## Tests

- `commands::attachment_download` unit tests: the moved Jira name tests, a
  hostile fallback id, case-insensitive names, generated names that are
  recorded, the terminal rule, and two property tests for any name and id.
- `commands::api` unit tests: the shown target, a relative `Location`, an
  invalid `Location`, statuses with no hint, and the typed command for each
  path form.
- `crates/cli/tests/confluence_attachment_download_e2e.rs`: 17 tests (9 from
  PR #205, two changed for the Jira naming and the result rows), including a
  hostile id in `--page`, `--format json`, `-o`, `<ID> --dir x` as a usage
  error, a listing that stops early, and escape sequences in a title, an id
  and an error body.
- `crates/api/src/download_tests.rs`: a send error after a redirect to a file
  service that does not answer has no redirect target URL in its text (a
  guard: reqwest 0.13 names the first URL), and a send error on the own site
  keeps its URL.
- `crates/cli/tests/jira_attachment_e2e.rs`: names that differ only in case.
- `crates/cli/tests/jira_api_e2e.rs`: a 302 to a second mock server on
  `confluence api`, with no request to that server, no token in the error,
  and the full `Location` with `-i`.
