# bb pr get Approvers Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add an `approvers` list to `bb pr get` output containing every participant with `approved == true` (regardless of role), alongside the existing `approvals` count and `reviewers` list.

**Architecture:** Add `ApproverRow<'a>` and `approver_rows(participants)` in `crates/cli/src/commands/bitbucket/pullrequests.rs`, wire `approvers` into `PrView` (omitted when empty or in Markdown), document the new keys in `output_keys.rs` so `--help` stays in sync, and update `CHANGELOG.md` and `todo.md`.

**Tech Stack:** Rust, `serde`, `atlassian-cli-output`, `cargo test`

---

### Task 1: Add `ApproverRow` and `approver_rows` to `pullrequests.rs`

**Files:**
- Modify: `crates/cli/src/commands/bitbucket/pullrequests.rs`

- [ ] **Step 1: Write failing unit tests for `approver_rows` and `pr_view` in `pullrequests.rs`**

Add these tests inside `#[cfg(test)] mod tests` in `crates/cli/src/commands/bitbucket/pullrequests.rs`:

```rust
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
        assert_eq!(rows[0].participated_on, "2025-01-01T10:00:00Z");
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
```

- [ ] **Step 2: Run the new tests to verify they fail**

Run: `cargo test -p atlassian-cli test_approver_rows`
Expected: FAIL to compile because `approver_rows` is not defined.

- [ ] **Step 3: Implement `ApproverRow`, `approver_rows`, and `PrView::approvers`**

In `crates/cli/src/commands/bitbucket/pullrequests.rs`, add `ApproverRow` and `approver_rows` next to `ReviewerRow` / `reviewer_rows`:

```rust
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
```

Update `PrView` and `pr_view`:

```rust
    /// Kept for the table, which cannot show a nested list.
    approvals: String,
    /// Every participant who approved the pull request, whatever their role.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    approvers: Vec<ApproverRow<'a>>,
```

And in `pr_view`:

```rust
    let approvals = participants.iter().filter(|part| part.approved).count();
    let approvers = match format {
        OutputFormat::Markdown => Vec::new(),
        _ => approver_rows(participants),
    };
    let reviewers = match format {
        OutputFormat::Markdown => Vec::new(),
        _ => reviewer_rows(participants, false),
    };
```

- [ ] **Step 4: Run unit tests to verify they pass**

Run: `cargo test -p atlassian-cli test_approver_rows test_pr_view_approvers`
Expected: PASS.

---

### Task 2: Document `approvers` in `output_keys.rs` and update e2e help test

**Files:**
- Modify: `crates/cli/src/commands/bitbucket/output_keys.rs`
- Modify: `crates/cli/tests/bb_output_keys_help_e2e.rs`

- [ ] **Step 1: Update `PR_GET`, add `PR_APPROVER`, and update `pr_get_help` in `output_keys.rs`**

In `PR_GET`, add right after `approvals`:

```rust
    optional("approvers", "list", "Absent when there are no approvals"),
```

Add `PR_APPROVER` right before `PR_REVIEWER`:

```rust
/// One entry of `approvers` in `pr get`.
pub(super) const PR_APPROVER: &[Key] = &[
    key("name", "string", "Display name"),
    key("uuid", "string", "The value that --reviewers accepts"),
    key("role", "string", "REVIEWER or PARTICIPANT"),
    key(
        "participated_on",
        "string",
        "Timestamp, empty when not reported",
    ),
];
```

Update `pr_get_help()`:

```rust
pub(super) fn pr_get_help() -> String {
    format!(
        "Get pull request details.\n\n\
         Output keys (-f json, -f yaml):\n{}\n\n\
         Keys of each `approvers` entry:\n{}\n\n\
         Keys of each `reviewers` entry:\n{}\n\n{}",
        key_lines(PR_GET),
        key_lines(PR_APPROVER),
        key_lines(PR_REVIEWER),
        raw_shape_note("/2.0/repositories/<workspace>/<repo>/pullrequests/<id>")
    )
}
```

Update `pr_get_help_lists_exactly_the_keys_of_the_view` in `output_keys.rs` to assert `PR_APPROVER` and that `approvers` is absent when empty:

```rust
        assert_documented(&view["approvers"][0], PR_APPROVER, true, "pr get approvers");
```
and for the empty case:
```rust
        assert!(view.get("approvers").is_none(), "{view}");
```

- [ ] **Step 2: Update `crates/cli/tests/bb_output_keys_help_e2e.rs`**

Include `"approvers"` in the checked keys and assert `help.contains("Keys of each `approvers` entry:")`.

- [ ] **Step 3: Run output_keys unit and e2e tests**

Run: `cargo test -p atlassian-cli output_keys` and `cargo test -p atlassian-cli --test bb_output_keys_help_e2e`
Expected: PASS.

---

### Task 3: Update `CHANGELOG.md`, `todo.md`, and run `make pre-commit`

**Files:**
- Modify: `CHANGELOG.md`
- Modify: `todo.md`

- [ ] **Step 1: Add an entry under `## [Unreleased]` in `CHANGELOG.md`** (no em dashes, describing the new `approvers` field in `bb pr get`).
- [ ] **Step 2: Append a line to `todo.md`**.
- [ ] **Step 3: Run `make pre-commit`** (`cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all --no-fail-fast`).
- [ ] **Step 4: Commit all changes on `feature/bb-pr-get-approvers`**.
