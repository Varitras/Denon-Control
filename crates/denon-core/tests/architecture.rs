use std::collections::HashSet;

use cargo_metadata::{DependencyKind, MetadataCommand, Package, PackageId};

const FORBIDDEN_IN_PROTOCOL: &[&str] = &["tokio", "reqwest", "rustls", "hyper", "socket2", "mio"];
const PROTOCOL_PACKAGE: &str = "denon-protocol";
const CORE_PACKAGE: &str = "denon-core";

#[test]
fn protocol_crate_has_no_io_dependencies() {
    let violations = forbidden_dependencies(PROTOCOL_PACKAGE, FORBIDDEN_IN_PROTOCOL);
    assert!(
        violations.is_empty(),
        "denon-protocol must stay free of I/O crates, found: {violations:?}. Move the I/O code to denon-core."
    );
}

#[test]
fn application_crates_use_only_core() {
    let metadata = MetadataCommand::new().exec().expect("cargo metadata");
    let violations: Vec<&str> = metadata
        .workspace_packages()
        .into_iter()
        .filter(|package| package.name != PROTOCOL_PACKAGE && package.name != CORE_PACKAGE)
        .filter(|package| {
            package
                .dependencies
                .iter()
                .any(|dependency| dependency.name == PROTOCOL_PACKAGE)
        })
        .map(|package| package.name.as_str())
        .collect();
    assert!(
        violations.is_empty(),
        "application crates must depend on denon-core, not denon-protocol: {violations:?}"
    );
}

/// Names of forbidden crates reachable through normal (non-dev, non-build) dependencies.
fn forbidden_dependencies(package_name: &str, forbidden: &[&str]) -> Vec<String> {
    let metadata = MetadataCommand::new().exec().expect("cargo metadata");
    let resolve = metadata
        .resolve
        .as_ref()
        .expect("resolved dependency graph");
    let root: &Package = metadata
        .workspace_packages()
        .into_iter()
        .find(|package| package.name == package_name)
        .expect("package exists in workspace");

    let mut visited: HashSet<PackageId> = HashSet::new();
    let mut pending = vec![root.id.clone()];
    let mut violations = Vec::new();
    while let Some(identifier) = pending.pop() {
        if !visited.insert(identifier.clone()) {
            continue;
        }
        let node = resolve
            .nodes
            .iter()
            .find(|node| node.id == identifier)
            .expect("node in graph");
        for dependency in &node.deps {
            let is_normal = dependency
                .dep_kinds
                .iter()
                .any(|kind| kind.kind == DependencyKind::Normal);
            if !is_normal {
                continue;
            }
            let name = metadata[&dependency.pkg].name.to_string();
            if forbidden.contains(&name.as_str()) {
                violations.push(name);
            }
            pending.push(dependency.pkg.clone());
        }
    }
    violations.sort();
    violations.dedup();
    violations
}
