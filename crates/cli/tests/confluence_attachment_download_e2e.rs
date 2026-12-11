//! End-to-end tests for `confluence attachment download` (#204).
//!
//! The command gained `--output -` (stdout), a default file name, `--force`,
//! and `--page <ID> --dir <DIR>` to fetch every attachment of a page. Before,
//! `--output -` created a file literally named `-`. These drive the built
//! binary against a mock server and assert on the bytes written.

use std::path::Path;
use std::process::Command;

use tempfile::TempDir;
use wiremock::matchers::{header_exists, method, path as path_matcher, query_param};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const BIN: &str = env!("CARGO_BIN_EXE_atlassian-cli");

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfake-png-bytes\x00\xff";
const SVG: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>";

fn write_config(dir: &Path, base_url: &str) -> std::path::PathBuf {
    let config_path = dir.join("config.yaml");
    std::fs::write(
        &config_path,
        format!(
            "default_profile: local\nprofiles:\n  local:\n    email: dev@example.com\n    base_url: {base_url}\n"
        ),
    )
    .unwrap();
    config_path
}

/// Run the CLI with `cwd` as working directory, isolated from the real config.
fn run(config: &Path, cwd: &Path, args: &[&str]) -> std::process::Output {
    Command::new(BIN)
        .arg("--config")
        .arg(config)
        .current_dir(cwd)
        .env("HOME", config.parent().unwrap_or_else(|| Path::new(".")))
        .env(
            "ATLASSIAN_CLI_CONFIG_DIR",
            config.parent().unwrap_or_else(|| Path::new(".")),
        )
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("ATLASSIAN_API_TOKEN")
        .env_remove("ATLASSIAN_BITBUCKET_TOKEN")
        .env_remove("BITBUCKET_TOKEN")
        .args(args)
        .env("ATLASSIAN_CLI_TOKEN_LOCAL", "fake-token")
        .output()
        .expect("failed to run the CLI")
}

fn detail(id: &str, title: &str, link: &str) -> serde_json::Value {
    serde_json::json!({"id": id, "title": title, "downloadLink": link})
}

/// Mount the metadata endpoint for one attachment and its bytes.
async fn mount_attachment(server: &MockServer, id: &str, title: &str, file: &str, bytes: &[u8]) {
    let link = format!("/download/attachments/12345/{file}?version=1&api=v2");
    Mock::given(method("GET"))
        .and(path_matcher(format!("/wiki/api/v2/attachments/{id}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(detail(id, title, &link)))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path_matcher(format!(
            "/wiki/download/attachments/12345/{file}"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes.to_vec()))
        .mount(server)
        .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn output_file_receives_the_exact_bytes() {
    let server = MockServer::start().await;
    mount_attachment(&server, "att1", "logo.png", "logo.png", PNG).await;
    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), &server.uri());

    let out = run(
        &config,
        dir.path(),
        &[
            "confluence",
            "attachment",
            "download",
            "att1",
            "--output",
            "out.png",
        ],
    );

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(dir.path().join("out.png")).unwrap(), PNG);
}

/// The reported bug: `--output -` wrote a file named `-` instead of stdout.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn output_dash_streams_only_the_bytes_to_stdout() {
    let server = MockServer::start().await;
    mount_attachment(&server, "att1", "logo.png", "logo.png", PNG).await;
    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), &server.uri());

    let out = run(
        &config,
        dir.path(),
        &[
            "confluence",
            "attachment",
            "download",
            "att1",
            "--output",
            "-",
        ],
    );

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Nothing but the bytes: no success line mixed into the stream.
    assert_eq!(out.stdout, PNG);
    assert!(
        !dir.path().join("-").exists(),
        "a file named '-' was created"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_output_the_title_is_used_in_the_current_directory() {
    let server = MockServer::start().await;
    mount_attachment(&server, "att1", "diagram.svg", "diagram.svg", SVG).await;
    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), &server.uri());

    let out = run(
        &config,
        dir.path(),
        &["confluence", "attachment", "download", "att1"],
    );

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(dir.path().join("diagram.svg")).unwrap(), SVG);
}

/// A title chosen by the uploader must not write outside the working directory.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_path_in_the_title_does_not_escape_the_directory() {
    let server = MockServer::start().await;
    mount_attachment(&server, "att1", "../../escaped.png", "escaped.png", PNG).await;
    let root = TempDir::new().unwrap();
    let work = root.path().join("a").join("b");
    std::fs::create_dir_all(&work).unwrap();
    let config = write_config(root.path(), &server.uri());

    let out = run(
        &config,
        &work,
        &["confluence", "attachment", "download", "att1"],
    );

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(work.join("escaped.png").exists());
    assert!(!root.path().join("escaped.png").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_existing_file_needs_force() {
    let server = MockServer::start().await;
    mount_attachment(&server, "att1", "logo.png", "logo.png", PNG).await;
    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), &server.uri());
    std::fs::write(dir.path().join("out.png"), b"keep me").unwrap();

    let out = run(
        &config,
        dir.path(),
        &[
            "confluence",
            "attachment",
            "download",
            "att1",
            "--output",
            "out.png",
        ],
    );
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--force"));
    assert_eq!(
        std::fs::read(dir.path().join("out.png")).unwrap(),
        b"keep me"
    );

    let out = run(
        &config,
        dir.path(),
        &[
            "confluence",
            "attachment",
            "download",
            "att1",
            "--output",
            "out.png",
            "--force",
        ],
    );
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read(dir.path().join("out.png")).unwrap(), PNG);
}

/// Confluence answers the download link with a redirect to a media host. The
/// bytes must arrive, and the profile's credentials must not go to that host.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_redirect_to_the_media_host_is_followed_without_credentials() {
    let media = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path_matcher("/file/logo.png"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(PNG.to_vec()))
        .mount(&media)
        .await;

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/api/v2/attachments/att1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(detail(
            "att1",
            "logo.png",
            "/download/attachments/12345/logo.png?version=1&api=v2",
        )))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/download/attachments/12345/logo.png"))
        .and(header_exists("authorization"))
        .respond_with(ResponseTemplate::new(302).insert_header(
            "location",
            format!("{}/file/logo.png", media.uri()).as_str(),
        ))
        .mount(&server)
        .await;

    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), &server.uri());

    let out = run(
        &config,
        dir.path(),
        &[
            "confluence",
            "attachment",
            "download",
            "att1",
            "--output",
            "-",
        ],
    );

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, PNG);
    let media_requests: Vec<Request> = media.received_requests().await.unwrap();
    assert_eq!(media_requests.len(), 1);
    assert!(
        !media_requests[0].headers.contains_key("authorization"),
        "credentials leaked to the media host"
    );
}

/// `--page` reads every page of the listing, keeps duplicate titles apart
/// (also where only the case differs) and writes into `--dir`, creating it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn page_download_fetches_all_listing_pages_into_the_directory() {
    let server = MockServer::start().await;

    let first = serde_json::json!({
        "results": [
            detail("att1", "logo.png", "/download/attachments/12345/logo.png?version=1&api=v2"),
            detail("att2", "Logo.png", "/download/attachments/12345/logo2.png?version=1&api=v2"),
        ],
        "_links": {"next": "/wiki/api/v2/pages/12345/attachments?cursor=page2"}
    });
    let second = serde_json::json!({
        "results": [
            detail("att3", "diagram.svg", "/download/attachments/12345/diagram.svg?version=1&api=v2"),
        ],
        "_links": {}
    });
    // The cursor request is mounted first so it wins over the plain listing.
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/api/v2/pages/12345/attachments"))
        .and(query_param("cursor", "page2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(second))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/api/v2/pages/12345/attachments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(first))
        .expect(1)
        .mount(&server)
        .await;
    for (file, bytes) in [
        ("logo.png", PNG),
        ("logo2.png", b"second".as_slice()),
        ("diagram.svg", SVG),
    ] {
        Mock::given(method("GET"))
            .and(path_matcher(format!(
                "/wiki/download/attachments/12345/{file}"
            )))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes.to_vec()))
            .mount(&server)
            .await;
    }

    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), &server.uri());

    let out = run(
        &config,
        dir.path(),
        &[
            "confluence",
            "attachment",
            "download",
            "--page",
            "12345",
            "--dir",
            "out/files",
        ],
    );

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let target = dir.path().join("out").join("files");
    assert_eq!(std::fs::read(target.join("logo.png")).unwrap(), PNG);
    // `Logo.png` and `logo.png` are one file on macOS and Windows, so the
    // second gets its id as a prefix, as `jira attachment download` does.
    assert_eq!(
        std::fs::read(target.join("att2-Logo.png")).unwrap(),
        b"second"
    );
    assert_eq!(std::fs::read(target.join("diagram.svg")).unwrap(), SVG);
}

/// One failed file does not stop the others, but the run exits non-zero.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn page_download_reports_a_failed_file_and_continues() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/api/v2/pages/12345/attachments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "results": [
                detail("att1", "gone.png", "/download/attachments/12345/gone.png?version=1&api=v2"),
                detail("att2", "ok.svg", "/download/attachments/12345/ok.svg?version=1&api=v2"),
            ],
            "_links": {}
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/download/attachments/12345/gone.png"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/download/attachments/12345/ok.svg"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(SVG.to_vec()))
        .mount(&server)
        .await;

    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), &server.uri());

    let out = run(
        &config,
        dir.path(),
        &["confluence", "attachment", "download", "--page", "12345"],
    );

    assert_eq!(out.status.code(), Some(1));
    // One row for each attachment, as `jira attachment download --issue` has.
    let stdout = String::from_utf8_lossy(&out.stdout);
    let failed_row = stdout
        .lines()
        .find(|line| line.contains("att1"))
        .unwrap_or_else(|| panic!("no row for att1 in: {stdout}"));
    assert!(failed_row.contains("failed"), "row: {failed_row}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("1 of 2 attachment(s) failed"),
        "stderr: {stderr}"
    );
    assert_eq!(std::fs::read(dir.path().join("ok.svg")).unwrap(), SVG);
}

#[test]
fn output_and_page_cannot_be_combined() {
    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), "http://127.0.0.1:9");

    let out = run(
        &config,
        dir.path(),
        &[
            "confluence",
            "attachment",
            "download",
            "--page",
            "12345",
            "--output",
            "x.png",
        ],
    );

    assert_eq!(out.status.code(), Some(2), "clap usage error expected");
}

/// `--dir` belongs to `--page`. With an attachment id it is a usage error, not
/// an option that clap ignores.
#[test]
fn dir_without_page_is_a_usage_error() {
    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), "http://127.0.0.1:9");

    let out = run(
        &config,
        dir.path(),
        &["confluence", "attachment", "download", "att1", "--dir", "x"],
    );

    assert_eq!(out.status.code(), Some(2), "clap usage error expected");
    assert!(!dir.path().join("x").exists());
}

/// `-o` is the short form of `--output`, as in `jira attachment download`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn short_o_is_output() {
    let server = MockServer::start().await;
    mount_attachment(&server, "att1", "logo.png", "logo.png", PNG).await;
    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), &server.uri());

    let out = run(
        &config,
        dir.path(),
        &["confluence", "attachment", "download", "att1", "-o", "-"],
    );

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, PNG);
}

/// The id comes from the server too. An id with a path in it must not take the
/// file out of `--dir`, through the fallback name of an empty title or through
/// the prefix of a duplicate title.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_path_in_the_id_does_not_escape_the_directory() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/api/v2/pages/12345/attachments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "results": [
                detail("../../untitled", "", "/download/attachments/12345/one.bin?version=1&api=v2"),
                detail("att2", "same.png", "/download/attachments/12345/two.bin?version=1&api=v2"),
                detail("../../dup", "same.png", "/download/attachments/12345/three.bin?version=1&api=v2"),
            ],
            "_links": {}
        })))
        .mount(&server)
        .await;
    for (file, bytes) in [
        ("one.bin", b"one".as_slice()),
        ("two.bin", b"two".as_slice()),
        ("three.bin", b"three".as_slice()),
    ] {
        Mock::given(method("GET"))
            .and(path_matcher(format!(
                "/wiki/download/attachments/12345/{file}"
            )))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes.to_vec()))
            .mount(&server)
            .await;
    }

    let root = TempDir::new().unwrap();
    let work = root.path().join("a").join("b");
    std::fs::create_dir_all(&work).unwrap();
    let config = write_config(root.path(), &server.uri());

    let out = run(
        &config,
        &work,
        &[
            "confluence",
            "attachment",
            "download",
            "--page",
            "12345",
            "--dir",
            "out",
        ],
    );

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let target = work.join("out");
    assert_eq!(
        std::fs::read(target.join("attachment-untitled")).unwrap(),
        b"one"
    );
    assert_eq!(std::fs::read(target.join("same.png")).unwrap(), b"two");
    assert_eq!(
        std::fs::read(target.join("dup-same.png")).unwrap(),
        b"three"
    );
    let mut names: Vec<String> = std::fs::read_dir(&target)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["attachment-untitled", "dup-same.png", "same.png"]);
    assert!(!root.path().join("untitled").exists());
    assert!(!root.path().join("a").join("untitled").exists());
}

/// `--page` with `--format json` gives one JSON row for each attachment, like
/// `jira attachment download --issue`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn page_download_rows_follow_the_output_format() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/api/v2/pages/12345/attachments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "results": [
                detail("att1", "logo.png", "/download/attachments/12345/logo.png?version=1&api=v2"),
            ],
            "_links": {}
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/download/attachments/12345/logo.png"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(PNG.to_vec()))
        .mount(&server)
        .await;
    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), &server.uri());

    let out = run(
        &config,
        dir.path(),
        &[
            "--format",
            "json",
            "confluence",
            "attachment",
            "download",
            "--page",
            "12345",
            "--dir",
            "files",
        ],
    );

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is not JSON ({e}): {}",
            String::from_utf8_lossy(&out.stdout)
        )
    });
    assert_eq!(rows[0]["id"], "att1");
    assert_eq!(rows[0]["filename"], "logo.png");
    assert_eq!(rows[0]["size"], PNG.len());
    assert_eq!(rows[0]["status"], "ok");
    assert!(rows[0]["path"].as_str().unwrap().ends_with("logo.png"));
}

/// A single download to a file reports in the output format too.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn single_download_result_follows_the_output_format() {
    let server = MockServer::start().await;
    mount_attachment(&server, "att1", "logo.png", "logo.png", PNG).await;
    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), &server.uri());

    let out = run(
        &config,
        dir.path(),
        &[
            "--format",
            "json",
            "confluence",
            "attachment",
            "download",
            "att1",
            "-o",
            "out.png",
        ],
    );

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is not JSON ({e}): {}",
            String::from_utf8_lossy(&out.stdout)
        )
    });
    assert_eq!(result["id"], "att1");
    assert_eq!(std::fs::read(dir.path().join("out.png")).unwrap(), PNG);
}

/// A listing that stops before its end (here, an empty page that still has a
/// next link) must not look like a full download. The listed files are
/// written, and the command exits 1.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_listing_that_stops_early_is_an_error() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/api/v2/pages/12345/attachments"))
        .and(query_param("cursor", "page2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "results": [],
            "_links": {"next": "/wiki/api/v2/pages/12345/attachments?cursor=page3"}
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/api/v2/pages/12345/attachments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "results": [
                detail("att1", "logo.png", "/download/attachments/12345/logo.png?version=1&api=v2"),
            ],
            "_links": {"next": "/wiki/api/v2/pages/12345/attachments?cursor=page2"}
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/download/attachments/12345/logo.png"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(PNG.to_vec()))
        .mount(&server)
        .await;
    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), &server.uri());

    let out = run(
        &config,
        dir.path(),
        &["confluence", "attachment", "download", "--page", "12345"],
    );

    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("stopped before its end"),
        "stderr: {stderr}"
    );
    assert_eq!(std::fs::read(dir.path().join("logo.png")).unwrap(), PNG);
}

/// The uploader chose the title. An escape sequence in it must not reach the
/// terminal through the success message, and not the file name either.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn control_characters_in_the_title_do_not_reach_stdout() {
    let server = MockServer::start().await;
    mount_attachment(
        &server,
        "att1",
        "\u{1b}]0;pwned\u{7}logo.png",
        "logo.png",
        PNG,
    )
    .await;
    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), &server.uri());

    let out = run(
        &config,
        dir.path(),
        &["confluence", "attachment", "download", "att1"],
    );

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!out.stdout.contains(&0x1b), "stdout: {:?}", out.stdout);
    assert!(!out.stdout.contains(&0x07), "stdout: {:?}", out.stdout);
    assert_eq!(
        std::fs::read(dir.path().join("]0;pwnedlogo.png")).unwrap(),
        PNG
    );
}

/// An id or an error body from the server with an escape sequence must not
/// reach the terminal through the rows of `--page`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn control_characters_in_page_rows_do_not_reach_stdout() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/api/v2/pages/12345/attachments"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "results": [
                detail("x\u{1b}]0;PWNED\u{7}", "ok.svg", "/download/attachments/12345/ok.svg?version=1&api=v2"),
                detail("att2", "bad.png", "/download/attachments/12345/bad.png?version=1&api=v2"),
            ],
            "_links": {}
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/download/attachments/12345/ok.svg"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(SVG.to_vec()))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_matcher("/wiki/download/attachments/12345/bad.png"))
        .respond_with(ResponseTemplate::new(400).set_body_string("bad \u{1b}[31mRED"))
        .mount(&server)
        .await;
    let dir = TempDir::new().unwrap();
    let config = write_config(dir.path(), &server.uri());

    let out = run(
        &config,
        dir.path(),
        &["confluence", "attachment", "download", "--page", "12345"],
    );

    assert_eq!(out.status.code(), Some(1));
    assert!(!out.stdout.contains(&0x1b), "stdout: {:?}", out.stdout);
    assert!(!out.stdout.contains(&0x07), "stdout: {:?}", out.stdout);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("x]0;PWNED"), "stdout: {stdout}");
    assert!(
        stdout.contains("RED"),
        "the error body is still shown: {stdout}"
    );
    assert_eq!(std::fs::read(dir.path().join("ok.svg")).unwrap(), SVG);
}
