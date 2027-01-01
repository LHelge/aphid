//! End-to-end tests for Markdown includes (`![[file.md]]`).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tempfile::TempDir;

use aphid::testutil::write_file;

mod common;

/// A site with a wiki page `errors` whose body is `body`, and a page `glossary`.
fn site_with_page(body: &str) -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let content = dir.path().join("content");
    let config_path = common::write_fixture_config(dir.path(), &content);
    write_file(
        &content.join("wiki/errors.md"),
        &format!("---\ntitle: Errors\n---\n{body}"),
    );
    write_file(
        &content.join("wiki/glossary.md"),
        "---\ntitle: Glossary\n---\nWords.\n",
    );
    (dir, config_path)
}

fn write_include(dir: &Path, name: &str, text: &str) {
    write_file(&dir.join("includes").join(name), text);
}

#[tokio::test]
async fn included_text_behaves_like_the_page() {
    let (dir, config_path) = site_with_page("Intro.\n\n![[generated/codes.md]]\n\nOutro.\n");
    write_include(
        dir.path(),
        "generated/codes.md",
        "# Codes\n\n| Code | Meaning |\n| --- | --- |\n| 1 | See [[glossary]] |\n",
    );
    let output = dir.path().join("dist");

    aphid::build(&config_path, &output).await.unwrap();

    let html = fs::read_to_string(output.join("wiki/errors/index.html")).unwrap();
    assert!(html.contains("<table>"), "{html}");
    assert!(html.contains(r#"<h2 id="codes">"#));
    assert!(html.contains(r##"href="#codes""##), "in the contents");
    assert!(html.contains(r#"<a href="/wiki/glossary/" class="wikilink">Glossary</a>"#));
    assert!(html.contains("<p>Outro.</p>"));

    let glossary = fs::read_to_string(output.join("wiki/glossary/index.html")).unwrap();
    assert!(glossary.contains("/wiki/errors/"), "backlink: {glossary}");

    // The file itself is not published.
    assert!(!output.join("includes").exists());
    assert!(!output.join("static/generated").exists());
}

#[tokio::test]
async fn a_missing_file_fails_the_build() {
    let (dir, config_path) = site_with_page("![[generated/codes.md]]\n");
    let output = dir.path().join("dist");
    let message = aphid::build(&config_path, &output)
        .await
        .expect_err("the file is missing")
        .to_string();
    assert!(
        message.contains(r#"page "errors" includes "generated/codes.md": file not found"#),
        "{message}"
    );
    assert!(!output.join("index.html").exists());
}

#[tokio::test]
async fn home_can_include_too() {
    let (dir, config_path) = site_with_page("");
    write_file(&dir.path().join("content/home.md"), "![[gone.md]]\n");
    let message = aphid::build(&config_path, &dir.path().join("dist"))
        .await
        .expect_err("the file is missing")
        .to_string();
    assert!(message.contains(r#"page "home.md""#), "{message}");
}

#[tokio::test]
async fn serve_shows_a_missing_file_and_rebuilds_when_it_changes() {
    use futures_util::StreamExt;
    use tokio_tungstenite::connect_async;

    let (dir, config_path) = site_with_page("![[live.md]]\n\n![[gone.md]]\n");
    write_include(dir.path(), "live.md", "before");

    let (port, _state, server_handle, watcher_handle) = aphid::serve::Server::new(&config_path)
        .unwrap()
        .spawn_test_with_watcher()
        .await
        .unwrap();
    let page = || async {
        reqwest::get(format!("http://127.0.0.1:{port}/wiki/errors/"))
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
    };

    let body = page().await;
    assert!(body.contains("<p>before</p>"), "{body}");
    assert!(body.contains(r#"class="include broken""#), "{body}");

    let (mut ws, _) = connect_async(format!("ws://127.0.0.1:{port}/ws"))
        .await
        .expect("WebSocket connect failed");
    tokio::time::sleep(Duration::from_millis(100)).await;
    write_include(dir.path(), "live.md", "after");

    let message = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .expect("no reload after the include changed")
        .expect("stream ended")
        .expect("ws error");
    assert_eq!(message.to_text().unwrap(), "reload");
    assert!(page().await.contains("<p>after</p>"));

    server_handle.abort();
    watcher_handle.abort();
}
