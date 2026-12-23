# bb pr get lists who approved the pull request

Status: in progress on `feature/bb-pr-get-approvers` (issue #214).

## Problem

`bb pr get` reports how many participants approved the pull request (the
`approvals` count), but not who they are. The `reviewers` list only holds
participants with `role == REVIEWER`, so a participant with role `PARTICIPANT`
who approved is counted in `approvals` and does not appear anywhere in the
output. Reading the names meant calling `bb pr reviewers --all` or `bb api`.

## Solution

Add an `approvers` list to the output of `bb pr get`, next to `approvals` and
`reviewers`. It holds every participant whose `approved` flag is true, whatever
their role. `approvals` stays a count string, and `reviewers` does not change.

Both values come from the same predicate, `participant.approved`, so
`approvals` always equals the length of `approvers`.

### Output

| Format | `approvers` |
| --- | --- |
| JSON, YAML | List of objects, omitted when there are no approvals |
| Table | Titled `approvers:` sub-table, rendered by `crates/output` as for `reviewers` |
| Markdown | Omitted, so a nested list is not flattened into one cell |

Each entry has these keys:

| Key | Value |
| --- | --- |
| `name` | `user.display_name` |
| `uuid` | `user.uuid`, empty when Bitbucket does not return it; the value that `--reviewers` accepts |
| `role` | `REVIEWER`, `PARTICIPANT` or the role Bitbucket returns |
| `participated_on` | Timestamp as Bitbucket returns it, empty when absent |

The `--help` text of `bb pr get` lists these keys from the `output_keys` table,
and a test keeps the help equal to the row types.

## Design notes

- `crates/cli/src/commands/bitbucket/pullrequests.rs`: a new `ApproverRow<'a>`
  (`Serialize`) and `approver_rows(participants) -> Vec<ApproverRow>` that keeps
  participants with `approved == true`. `PrView` gets an `approvers` field after
  `approvals`, with `skip_serializing_if = "Vec::is_empty"`.
- `pr_view` fills `approvers` for every format, and leaves it empty for
  Markdown, as it does for `reviewers`.
- `crates/cli/src/commands/bitbucket/output_keys.rs`: `optional("approvers",
  "list", ...)` in `PR_GET`, and a `PR_APPROVER` key table.
- No new API call. `GET /2.0/repositories/{workspace}/{repo}/pullrequests/{id}`
  already returns `participants`.

## Limitations

- Only `bb pr get` changes. `bb pr list` does not request participants, and
  `bb pr reviewers` keeps its current filter.
- An approver who is also a reviewer appears in both `approvers` and
  `reviewers` in table output. This is intentional: each list answers a
  different question.
- The list reflects the state at the time of the request. A participant who
  removes an approval is no longer listed.

## Tests

Unit tests in `pullrequests.rs`:

- `approver_rows` keeps an approving reviewer and an approving `PARTICIPANT`,
  and drops changes-requested and no-response participants.
- `approver_rows` returns an empty list when nobody approved.
- `approvers.len()` equals the `approvals` count.
- `pr_view` includes `approvers` for JSON and table, and omits it for markdown
  and when empty.
- A missing `uuid` or `participated_on` gives an empty string, not a failure.

Help consistency in `output_keys.rs`, and the e2e check in
`crates/cli/tests/bb_output_keys_help_e2e.rs`, cover the new keys. The
Bitbucket wiremock tests in `crates/cli/tests/bitbucket_integration.rs` cover
the request path.
