//! Workspace manifest rules that a build alone does not catch.

use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every `Cargo.toml` in the workspace: the root and each member.
fn manifests() -> Vec<PathBuf> {
    let root = workspace_root();
    let text = fs::read_to_string(root.join("Cargo.toml")).expect("the root Cargo.toml reads");
    let doc: toml::Table = text.parse().expect("the root Cargo.toml parses");
    let members = doc["workspace"]["members"]
        .as_array()
        .expect("workspace.members is a list");
    let mut out = vec![root.join("Cargo.toml")];
    out.extend(members.iter().map(|m| {
        root.join(m.as_str().expect("a member is a path string"))
            .join("Cargo.toml")
    }));
    out
}

/// The dependency tables of one manifest: `[dependencies]`, `[dev-dependencies]`,
/// `[build-dependencies]`, `[workspace.dependencies]` and every
/// `[target.'cfg(..)'.*dependencies]`.
fn dependency_tables(doc: &toml::Table) -> Vec<(String, &toml::Table)> {
    const KINDS: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];
    let mut out = Vec::new();
    for kind in KINDS {
        if let Some(t) = doc.get(kind).and_then(|v| v.as_table()) {
            out.push((kind.to_string(), t));
        }
    }
    if let Some(t) = doc
        .get("workspace")
        .and_then(|w| w.get("dependencies"))
        .and_then(|v| v.as_table())
    {
        out.push(("workspace.dependencies".to_string(), t));
    }
    if let Some(targets) = doc.get("target").and_then(|v| v.as_table()) {
        for (cfg, body) in targets {
            for kind in KINDS {
                if let Some(t) = body.get(kind).and_then(|v| v.as_table()) {
                    out.push((format!("target.{cfg}.{kind}"), t));
                }
            }
        }
    }
    out
}

/// The names of the `path` dependencies in `doc` that also carry a `version`.
fn versioned_path_dependencies(doc: &toml::Table) -> Vec<String> {
    let mut out = Vec::new();
    for (kind, table) in dependency_tables(doc) {
        for (name, spec) in table {
            if let Some(spec) = spec.as_table()
                && spec.contains_key("path")
                && spec.contains_key("version")
            {
                out.push(format!("[{kind}] {name}"));
            }
        }
    }
    out
}

/// A `path` dependency that also carries a `version` breaks the first minor
/// release: a caret requirement such as `0.4.0` stops matching the workspace
/// once it moves to `0.5.0` (docs/GOTCHAS.md, "Release Pipeline and Updater").
#[test]
fn no_path_dependency_carries_a_version() {
    let mut offenders = Vec::new();
    for manifest in manifests() {
        let text = fs::read_to_string(&manifest).unwrap();
        let doc: toml::Table = text.parse().unwrap();
        for found in versioned_path_dependencies(&doc) {
            offenders.push(format!("{} {found}", manifest.display()));
        }
    }
    assert!(
        offenders.is_empty(),
        "path dependencies must not also carry a version: {offenders:?}"
    );
}

/// Each member takes its version from `[workspace.package]`, which is what
/// scripts/update-version.ps1 moves.
#[test]
fn every_member_takes_the_workspace_version() {
    for manifest in manifests().into_iter().skip(1) {
        let text = fs::read_to_string(&manifest).unwrap();
        let doc: toml::Table = text.parse().unwrap();
        let version = &doc["package"]["version"];
        assert_eq!(
            version.get("workspace").and_then(|v| v.as_bool()),
            Some(true),
            "{} must say version.workspace = true",
            manifest.display()
        );
    }
}

/// The checker itself: an inline path dependency with a version is caught.
#[test]
fn the_checker_finds_a_versioned_path_dependency() {
    let doc: toml::Table = r#"
        [dependencies]
        good = { path = "../good" }
        bad = { path = "../bad", version = "0.1.0" }
        [target.'cfg(windows)'.dependencies]
        worse = { path = "../worse", version = "0.1.0" }
    "#
    .parse()
    .unwrap();
    assert_eq!(
        versioned_path_dependencies(&doc),
        [
            "[dependencies] bad",
            "[target.cfg(windows).dependencies] worse"
        ]
    );
}
