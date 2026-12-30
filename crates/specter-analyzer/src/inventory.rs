//! Bounded manifest and workflow inputs shared by both evidence checks.

use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(crate) struct Inventory {
    pub(crate) has_lockfile: bool,
    pub(crate) incomplete: bool,
    unsupported: bool,
    files: BTreeMap<String, PathBuf>,
}

fn workflow(rel: &str) -> bool {
    rel.strip_prefix(".github/workflows/").is_some_and(|name| {
        !name.contains('/') && (name.ends_with(".yml") || name.ends_with(".yaml"))
    })
}

impl Inventory {
    pub(crate) fn observe(&mut self, rel: &str, path: &Path) {
        let name = rel.rsplit('/').next().unwrap_or_default();
        let lock = matches!(
            name,
            "Cargo.lock"
                | "package-lock.json"
                | "pnpm-lock.yaml"
                | "bun.lock"
                | "uv.lock"
                | "go.sum"
                | "yarn.lock"
        );
        self.has_lockfile |= lock;
        self.unsupported |= (lock && !matches!(rel, "Cargo.lock" | "package-lock.json"))
            || matches!(
                name,
                "go.mod" | "pyproject.toml" | "requirements.txt" | "Gemfile" | "pom.xml"
            );
        let needed = matches!(name, "Cargo.toml" | "package.json")
            || matches!(
                rel,
                "Cargo.lock" | "package-lock.json" | "README.md" | "CONTRIBUTING.md"
            )
            || workflow(rel);
        if !needed {
            return;
        }
        if self.files.len() >= 256 || path.is_symlink() {
            self.incomplete = true;
            return;
        }
        self.files.insert(rel.to_owned(), path.to_owned());
    }

    /// Only open paths obtained from the walker. Workspace member declarations
    /// from manifests are used as lookup keys and never passed to the filesystem.
    pub(crate) fn read(&self, rel: &str) -> Option<String> {
        let limit = if matches!(rel, "Cargo.lock" | "package-lock.json") {
            8 << 20
        } else {
            256 << 10
        };
        let mut text = String::new();
        let bytes = fs::File::open(self.files.get(rel)?)
            .ok()?
            .take(limit + 1)
            .read_to_string(&mut text)
            .ok()?;
        (bytes as u64 <= limit).then_some(text)
    }

    pub(crate) fn manifests(&self, filename: &str) -> impl Iterator<Item = &str> {
        self.files
            .keys()
            .map(String::as_str)
            .filter(move |p| p.rsplit('/').next() == Some(filename))
    }

    pub(crate) fn workflows(&self) -> impl Iterator<Item = String> {
        self.files
            .keys()
            .filter(|path| workflow(path))
            .filter_map(|path| self.read(path))
    }

    pub(crate) fn dependency_scope_complete(&self) -> bool {
        !self.incomplete
            && !self.unsupported
            && (!self.files.contains_key("Cargo.lock") || self.files.contains_key("Cargo.toml"))
            && (!self.files.contains_key("package-lock.json")
                || self.files.contains_key("package.json"))
    }
}
