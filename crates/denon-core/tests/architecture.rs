use std::collections::HashSet;
use std::fs;

use cargo_metadata::{DependencyKind, MetadataCommand, Package, PackageId};

const FORBIDDEN_IN_PROTOCOL: &[&str] = &["tokio", "reqwest", "rustls", "hyper", "socket2", "mio"];
const PROTOCOL_PACKAGE: &str = "denon-protocol";
const CORE_PACKAGE: &str = "denon-core";
const CLI_PACKAGE: &str = "denon-cli";
const DESKTOP_PACKAGE: &str = "denon-desktop";
const MOBILE_PACKAGE: &str = "denon-mobile";
const FORBIDDEN_IN_APPLICATIONS: &[&str] = &["reqwest", "rustls", "socket2"];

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
    let packages = metadata.workspace_packages();
    let application_packages: Vec<&str> = packages
        .iter()
        .map(|package| package.name.as_str())
        .filter(|name| *name != PROTOCOL_PACKAGE && *name != CORE_PACKAGE)
        .collect();
    assert!(
        application_packages.contains(&CLI_PACKAGE),
        "the guard must see the CLI crate, found: {application_packages:?}"
    );
    assert!(
        application_packages.contains(&DESKTOP_PACKAGE),
        "the guard must see the desktop crate, found: {application_packages:?}"
    );
    assert!(
        application_packages.contains(&MOBILE_PACKAGE),
        "the guard must see the Android crate, found: {application_packages:?}"
    );
    let violations = protocol_dependents(&packages);
    assert!(
        violations.is_empty(),
        "application crates must depend on denon-core, not denon-protocol: {violations:?}"
    );
}

#[test]
fn filter_reports_protocol_dependent() {
    let package: Package = serde_json::from_value(serde_json::json!({
        "name": "offender",
        "version": "0.1.0",
        "id": "path+file:///offender#0.1.0",
        "source": null,
        "dependencies": [{
            "name": PROTOCOL_PACKAGE,
            "source": null,
            "req": "*",
            "kind": null,
            "optional": false,
            "uses_default_features": true,
            "features": [],
            "target": null,
            "rename": null,
            "registry": null,
            "path": null
        }],
        "targets": [],
        "features": {},
        "manifest_path": "offender/Cargo.toml"
    }))
    .expect("minimal package");
    assert_eq!(protocol_dependents(&[&package]), vec!["offender"]);
}

#[test]
fn applications_have_no_direct_network_dependencies() {
    let metadata = MetadataCommand::new().exec().expect("cargo metadata");
    for application in [CLI_PACKAGE, DESKTOP_PACKAGE, MOBILE_PACKAGE] {
        let package = metadata
            .workspace_packages()
            .into_iter()
            .find(|package| package.name == application)
            .unwrap_or_else(|| panic!("{application} exists in workspace"));
        let violations: Vec<&str> = package
            .dependencies
            .iter()
            .filter(|dependency| dependency.kind == DependencyKind::Normal)
            .map(|dependency| dependency.name.as_str())
            .filter(|name| FORBIDDEN_IN_APPLICATIONS.contains(name))
            .collect();
        assert!(
            violations.is_empty(),
            "{application} must reach the network through denon-core only, found: {violations:?}"
        );
    }
}

/// Application packages (everything but protocol and core) that depend on the protocol crate.
fn protocol_dependents<'a>(packages: &[&'a Package]) -> Vec<&'a str> {
    packages
        .iter()
        .filter(|package| package.name != PROTOCOL_PACKAGE && package.name != CORE_PACKAGE)
        .filter(|package| {
            package
                .dependencies
                .iter()
                .any(|dependency| dependency.name == PROTOCOL_PACKAGE)
        })
        .map(|package| package.name.as_str())
        .collect()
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

/// Cargo puts the package version into the identity of every build artifact, so counting it per
/// commit left a full new set in target/ each time. The product version lives in VERSION.
const FIXED_CARGO_VERSION: &str = "0.0.0";
// Split so this guard does not find itself.
const PACKAGE_VERSION_VARIABLE: &str = concat!("CARGO_PKG_", "VERSION");

#[test]
fn the_cargo_version_stays_fixed() {
    let metadata = MetadataCommand::new().exec().expect("cargo metadata");
    let counted: Vec<String> = metadata
        .workspace_packages()
        .into_iter()
        .filter(|package| package.version.to_string() != FIXED_CARGO_VERSION)
        .map(|package| format!("{} {}", package.name, package.version))
        .collect();
    assert!(
        counted.is_empty(),
        "workspace packages must stay at {FIXED_CARGO_VERSION}; count VERSION instead: {counted:?}"
    );
}

#[test]
fn no_crate_takes_its_version_from_cargo() {
    let crates = std::path::Path::new(
        &std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"),
    )
    .join("..");
    let mut offenders = Vec::new();
    let mut pending = vec![crates];
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(&folder).expect("readable folder") {
            let path = entry.expect("folder entry").path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            let is_rust = path.extension().is_some_and(|extension| extension == "rs");
            let source = std::fs::read_to_string(&path).unwrap_or_default();
            let uses_package_version = is_rust && source.contains(PACKAGE_VERSION_VARIABLE);
            if uses_package_version {
                offenders.push(path.display().to_string());
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "use env!(\"APP_VERSION\") from build.rs instead of {PACKAGE_VERSION_VARIABLE}: {offenders:?}"
    );
}

const ZONE_COUNT_COMPARISON: &str = "zones >=";
const ZONE_RULE_OWNER: &str = "capabilities.rs";

/// The rule "the receiver has a zone 2" lives in `Capabilities::has_zone2`; a copy of its
/// comparison in another crate would drift from it.
#[test]
fn only_capabilities_compares_the_zone_count() {
    let crates = std::path::PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"),
    )
    .parent()
    .expect("crates directory")
    .to_path_buf();
    let mut offenders = Vec::new();
    let mut pending = vec![crates.clone()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory)
            .expect("readable directory")
            .flatten()
        {
            let path = entry.path();
            let name = entry.file_name();
            if path.is_dir() && name != "target" {
                pending.push(path);
                continue;
            }
            let is_source = path.extension().is_some_and(|extension| extension == "rs")
                // Below `crates` only: the checkout itself may lie in a folder named `src`.
                && path
                    .strip_prefix(&crates)
                    .expect("below the crates directory")
                    .components()
                    .any(|component| component.as_os_str() == "src");
            if !is_source || name == ZONE_RULE_OWNER {
                continue;
            }
            let text = fs::read_to_string(&path).expect("readable source");
            if text.contains(ZONE_COUNT_COMPARISON) {
                offenders.push(path.display().to_string());
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "use Capabilities::has_zone2 instead: {offenders:?}"
    );
}
