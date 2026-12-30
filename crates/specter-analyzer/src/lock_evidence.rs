//! Read-only checks for root Cargo and npm workspaces. Unsupported layouts
//! retain lockfile-presence credit. Package managers remain authoritative.

use crate::inventory::Inventory;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use semver::{Version, VersionReq};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn parse_toml(files: &Inventory, name: &str) -> Option<Value> {
    toml::from_str(&files.read(name)?).ok()
}

fn parse_json(files: &Inventory, name: &str) -> Option<Value> {
    serde_json::from_str(&files.read(name)?).ok()
}

/// Limit member matching to explicit relative paths. A missing or unlisted
/// manifest prevents the scan from attesting to workspace-wide coverage.
fn workspace_matches(files: &Inventory, filename: &str, members: &Value) -> bool {
    let declared: Option<BTreeSet<_>> = members
        .as_array()
        .into_iter()
        .flatten()
        .map(Value::as_str)
        .collect();
    let actual: BTreeSet<_> = files
        .manifests(filename)
        .filter_map(|p| p.rsplit_once('/').map(|(dir, _)| dir))
        .collect();
    (members.is_null() || members.is_array()) && declared.as_ref() == Some(&actual)
}

fn compatible(version: &Value, requirement: &str) -> bool {
    version
        .as_str()
        .and_then(|s| Version::parse(s).ok())
        .is_some_and(|v| VersionReq::parse(requirement).is_ok_and(|r| r.matches(&v)))
}

fn registry_package(pkg: &Value) -> bool {
    pkg["source"]
        .as_str()
        .is_some_and(|s| s.starts_with("registry+https://"))
        && pkg["checksum"]
            .as_str()
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
}

type CargoIndex<'a> = BTreeMap<&'a str, Vec<&'a Value>>;

fn cargo_package_matches(manifest: &Value, root: &Value, index: &CargoIndex<'_>) -> Option<()> {
    let package = manifest.get("package")?;
    let name = package["name"].as_str()?;
    let version = if package["version"]["workspace"] == true {
        &root["workspace"]["package"]["version"]
    } else {
        &package["version"]
    };
    let local = index
        .get(name)?
        .iter()
        .find(|p| p.get("source").is_none() && &p["version"] == version)?;
    let edges = local["dependencies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    let mut expected = BTreeMap::new();
    for edge in edges {
        let mut parts = edge.split_whitespace();
        expected.insert(parts.next()?, parts.next());
    }

    let mut direct = BTreeSet::new();
    for section in ["dependencies", "dev-dependencies", "build-dependencies"] {
        let Some(deps) = manifest.get(section) else {
            continue;
        };
        for (key, raw) in deps.as_object()? {
            let spec = if raw["workspace"] == true {
                &root["workspace"]["dependencies"][key]
            } else {
                raw
            };
            let dep = spec["package"].as_str().unwrap_or(key);
            direct.insert(dep);
            let locked_version = expected.get(dep)?;
            let path_dep = spec["path"].is_string();
            let requirement = spec.as_str().or_else(|| spec["version"].as_str());
            index.get(dep)?.iter().find(|p| {
                locked_version.is_none_or(|v| p["version"] == v)
                    && path_dep == p.get("source").is_none()
                    && requirement.map_or(path_dep, |req| compatible(&p["version"], req))
            })?;
        }
    }
    (direct.len() == expected.len() && manifest.get("target").is_none()).then_some(())
}

pub(crate) fn cargo(files: &Inventory) -> bool {
    check_cargo(files).is_some()
}

fn check_cargo(files: &Inventory) -> Option<()> {
    let root = parse_toml(files, "Cargo.toml")?;
    let lock = parse_toml(files, "Cargo.lock")?;
    let packages = lock["package"].as_array()?;
    let mut index = CargoIndex::new();
    for package in packages {
        Version::parse(package["version"].as_str()?).ok()?;
        index
            .entry(package["name"].as_str()?)
            .or_default()
            .push(package);
    }
    let remote: Vec<_> = packages
        .iter()
        .filter(|p| p.get("source").is_some())
        .collect();
    let valid = matches!(lock["version"].as_u64(), Some(3 | 4))
        && !remote.is_empty()
        && remote.iter().all(|p| registry_package(p))
        && workspace_matches(files, "Cargo.toml", &root["workspace"]["members"]);
    valid.then_some(())?;
    let mut count = 0;
    for path in files.manifests("Cargo.toml") {
        let manifest = parse_toml(files, path)?;
        if path == "Cargo.toml" && manifest.get("package").is_none() {
            continue;
        }
        cargo_package_matches(&manifest, &root, &index)?;
        count += 1;
    }
    (count > 0 && count + remote.len() == packages.len()).then_some(())
}

fn npm_integrity(package: &Value) -> bool {
    package["integrity"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha512-"))
        .and_then(|s| STANDARD.decode(s).ok())
        .is_some_and(|bytes| bytes.len() == 64)
        && package["resolved"]
            .as_str()
            .is_some_and(|url| url.starts_with("https://"))
        && package["version"]
            .as_str()
            .is_some_and(|v| Version::parse(v).is_ok())
}

fn npm_member_matches(manifest: &Value, packages: &Value, dir: &str) -> Option<()> {
    let locked = packages.get(dir)?;
    for field in [
        "name",
        "version",
        "workspaces",
        "dependencies",
        "devDependencies",
        "optionalDependencies",
        "peerDependencies",
    ] {
        (manifest.get(field) == locked.get(field)).then_some(())?;
    }
    let name = manifest["name"].as_str()?;
    if !dir.is_empty() {
        let link = &packages[format!("node_modules/{name}")];
        (link["link"] == true && link["resolved"] == dir).then_some(())?;
    }
    for section in ["dependencies", "devDependencies", "optionalDependencies"] {
        let Some(deps) = manifest.get(section) else {
            continue;
        };
        for (key, value) in deps.as_object()? {
            let req = value.as_str()?;
            let path = format!("node_modules/{key}");
            let entry = packages
                .get(format!("{dir}/{path}"))
                .or_else(|| packages.get(&path))?;
            // npm bare versions are exact. Only use Cargo's semver matcher for
            // the shared caret and tilde subset of the two syntaxes.
            let matches = if req.starts_with(['^', '~']) {
                compatible(&entry["version"], req)
            } else {
                entry["version"] == req
            };
            matches.then_some(())?;
        }
    }
    Some(())
}

pub(crate) fn npm(files: &Inventory) -> bool {
    check_npm(files).is_some()
}

fn check_npm(files: &Inventory) -> Option<()> {
    let root = parse_json(files, "package.json")?;
    let lock = parse_json(files, "package-lock.json")?;
    let packages = &lock["packages"];
    (matches!(lock["lockfileVersion"].as_u64(), Some(2 | 3))
        && workspace_matches(files, "package.json", &root["workspaces"]))
    .then_some(())?;
    let mut external = 0;
    for (path, package) in packages.as_object()? {
        if !path.contains("node_modules/") {
            continue;
        }
        if package["link"] == true {
            let member = package["resolved"].as_str()?;
            root["workspaces"]
                .as_array()?
                .iter()
                .find(|v| *v == member)?;
            continue;
        }
        npm_integrity(package).then_some(())?;
        external += 1;
    }
    for path in files.manifests("package.json") {
        let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
        npm_member_matches(&parse_json(files, path)?, packages, dir)?;
    }
    (external > 0).then_some(())
}
