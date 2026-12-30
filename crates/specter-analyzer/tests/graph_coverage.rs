use specter_analyzer::{analyze_knowledge_graph, scan_repository};
use std::{fs, path::Path};

fn missing(root: &Path) -> usize {
    let report = analyze_knowledge_graph(root);
    let rule = report
        .architecture_rules
        .iter()
        .find(|r| r.rule_id == "ARCH-ORPHAN-ENDPOINT")
        .unwrap();
    assert_eq!(rule.examples.len(), rule.count.min(5));
    assert_eq!(rule.status, if rule.count == 0 { "pass" } else { "warn" });
    rule.count
}

#[test]
fn production_paths_cannot_cover_their_own_routes() {
    let root = tempfile::tempdir().unwrap();
    let server = root.path().join("crates/specter-server");
    fs::create_dir_all(server.join("src")).unwrap();
    fs::create_dir_all(server.join("tests")).unwrap();
    fs::write(
        server.join("src/latest.rs"),
        r#"
        router.route("/api/projects", get(list))
              .route("/api/projects/{id}/tasks", get(tasks));
    "#,
    )
    .unwrap();
    assert_eq!(missing(root.path()), 2);
    assert_eq!(missing(&server), 2);
    fs::write(
        server.join("tests/api.rs"),
        r#"get("/api/projects/{pid}/tasks?limit=3");"#,
    )
    .unwrap();
    assert_eq!(missing(root.path()), 1);
    assert_eq!(missing(&server), 1);
    fs::write(server.join("ui.spec.ts"), "fetch('/api/projects')").unwrap();
    assert_eq!(missing(root.path()), 0);
}

#[test]
fn full_count_is_independent_of_the_example_limit() {
    let root = tempfile::tempdir().unwrap();
    let routes: String = (0..8)
        .map(|i| format!(".route(\"/api/r{i}\", get(handler))\n"))
        .collect();
    fs::write(root.path().join("routes.rs"), routes).unwrap();
    assert_eq!(missing(root.path()), 8);
}

#[test]
fn six_hundred_lines_is_already_over_the_limit() {
    let root = tempfile::tempdir().unwrap();
    for count in [599, 600] {
        fs::write(
            root.path().join(format!("file{count}.rs")),
            "// line\n".repeat(count),
        )
        .unwrap();
    }
    let scan = scan_repository(root.path()).unwrap();
    let oversized: Vec<_> = scan
        .findings
        .iter()
        .filter(|f| f.rule_id == "MOD-OVERSIZED")
        .collect();
    assert_eq!(oversized.len(), 1);
    assert_eq!(oversized[0].file, "file600.rs");
}
