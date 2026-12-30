//! SEP-2640 Skills over MCP catalog (`io.modelcontextprotocol/skills`).
//!
//! Prefers `rmcp`'s native sandboxed [`SkillCatalog`] (`skills-fs`) whenever a
//! `skills/` directory is found (`SPECTER_SKILLS_DIR`, `./skills`, or relative to
//! the running binary), and falls back seamlessly to embedded byte-verified
//! skill packages so `skills/list`, `skills/get`, `resources/directory/read`, and
//! `resources/read` work identically from any working directory.

use rmcp::{
    ErrorData as McpError,
    handler::server::skill_catalog::SkillCatalog,
    model::{
        DIRECTORY_MIME_TYPE, GetSkillResult, ListSkillsResult, ReadResourceDirectoryResult,
        ReadResourceResult, Resource, ResourceContents, Skill, SkillFrontmatter, SkillResource,
        SkillResources,
    },
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;

const MARKDOWN_MIME: &str = "text/markdown";

struct EmbeddedFile {
    uri: &'static str,
    bytes: &'static [u8],
}

struct EmbeddedSkills {
    skills: Vec<Skill>,
    listed: Vec<Resource>,
    files: BTreeMap<&'static str, EmbeddedFile>,
    directories: BTreeMap<&'static str, Vec<Resource>>,
}

impl EmbeddedSkills {
    fn build() -> Self {
        let specs: &[(&str, &str, &str, &str, &str, &str)] = &[
            (
                "specter-architecture-graph",
                "Analyze repository structure, PageRank hotspots, blast radius, dead symbols, and the 6 Architecture Rules using Specter's tree-sitter knowledge and symbol graphs.",
                "skill://specter-architecture-graph",
                "references/architecture-rules.md",
                include_str!("../../../skills/specter-architecture-graph/SKILL.md"),
                include_str!(
                    "../../../skills/specter-architecture-graph/references/architecture-rules.md"
                ),
            ),
            (
                "specter-delivery",
                "Execute Specter's spec-first software delivery pipeline from assessment and PRD through architecture approval, Ed25519 DSSE gate signing, and [WO-XXX] commit provenance.",
                "skill://specter-delivery",
                "references/pipeline-stages.md",
                include_str!("../../../skills/specter-delivery/SKILL.md"),
                include_str!("../../../skills/specter-delivery/references/pipeline-stages.md"),
            ),
            (
                "specter-security-gate",
                "Enforce Specter's security posture using Regorus OPA Rego v1 policy packs, SpecterVeil PII/secret shielding, local security scanner bridges, and Ed25519 DSSE attestations.",
                "skill://specter-security-gate",
                "references/policy-packs.md",
                include_str!("../../../skills/specter-security-gate/SKILL.md"),
                include_str!("../../../skills/specter-security-gate/references/policy-packs.md"),
            ),
        ];

        // Static URI tuples matching the exact `specs` order above.
        let uris: &[(&str, &str, &str, &str, &str)] = &[
            (
                "skill://specter-architecture-graph/SKILL.md",
                "skill://specter-architecture-graph",
                "skill://specter-architecture-graph/references",
                "skill://specter-architecture-graph/references/architecture-rules.md",
                "architecture-rules.md",
            ),
            (
                "skill://specter-delivery/SKILL.md",
                "skill://specter-delivery",
                "skill://specter-delivery/references",
                "skill://specter-delivery/references/pipeline-stages.md",
                "pipeline-stages.md",
            ),
            (
                "skill://specter-security-gate/SKILL.md",
                "skill://specter-security-gate",
                "skill://specter-security-gate/references",
                "skill://specter-security-gate/references/policy-packs.md",
                "policy-packs.md",
            ),
        ];

        let mut skills = Vec::with_capacity(specs.len());
        let mut listed = Vec::with_capacity(specs.len());
        let mut files = BTreeMap::new();
        let mut directories = BTreeMap::new();

        for (spec, u) in specs.iter().zip(uris.iter()) {
            let (slug, desc, _root, _ref_rel, skill_md, ref_md) = *spec;
            let (skill_uri, root_uri, refs_dir_uri, ref_uri, ref_name) = *u;

            let skill_bytes = skill_md.as_bytes();
            let ref_bytes = ref_md.as_bytes();

            let skill = Skill::new(
                skill_uri,
                SkillFrontmatter::new(slug, desc),
                SkillResources::Files(vec![
                    SkillResource::from_bytes(skill_uri, skill_bytes),
                    SkillResource::from_bytes(ref_uri, ref_bytes),
                ]),
            );
            skills.push(skill);

            listed.push(
                Resource::new(skill_uri, slug)
                    .with_title(slug)
                    .with_description(desc)
                    .with_mime_type(MARKDOWN_MIME)
                    .with_size(skill_bytes.len() as u64),
            );

            files.insert(
                skill_uri,
                EmbeddedFile {
                    uri: skill_uri,
                    bytes: skill_bytes,
                },
            );
            files.insert(
                ref_uri,
                EmbeddedFile {
                    uri: ref_uri,
                    bytes: ref_bytes,
                },
            );

            directories.insert(
                root_uri,
                vec![
                    Resource::new(skill_uri, "SKILL.md")
                        .with_mime_type(MARKDOWN_MIME)
                        .with_size(skill_bytes.len() as u64),
                    Resource::new(refs_dir_uri, "references").with_mime_type(DIRECTORY_MIME_TYPE),
                ],
            );
            directories.insert(
                refs_dir_uri,
                vec![
                    Resource::new(ref_uri, ref_name)
                        .with_mime_type(MARKDOWN_MIME)
                        .with_size(ref_bytes.len() as u64),
                ],
            );
        }

        Self {
            skills,
            listed,
            files,
            directories,
        }
    }
}

enum Backend {
    Fs(SkillCatalog),
    Embedded(EmbeddedSkills),
}

impl std::fmt::Debug for Backend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Fs(_) => f.write_str("Backend::Fs(SkillCatalog)"),
            Self::Embedded(e) => f
                .debug_tuple("Backend::Embedded")
                .field(&e.skills.len())
                .finish(),
        }
    }
}

#[derive(Debug)]
pub struct SpecterSkillStore {
    backend: Backend,
}

impl SpecterSkillStore {
    /// Load skills from `SPECTER_SKILLS_DIR`, `./skills`, or `<exe_dir>/../../skills`,
    /// falling back to the compiled-in embedded SEP-2640 skill bundles.
    #[must_use]
    #[tracing::instrument(level = "debug", skip_all)]
    pub fn load_default() -> Self {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(dir) = std::env::var("SPECTER_SKILLS_DIR")
            && !dir.trim().is_empty()
        {
            candidates.push(PathBuf::from(dir));
        }
        candidates.push(PathBuf::from("skills"));
        if let Ok(exe) = std::env::current_exe()
            && let Some(root) = exe
                .parent()
                .and_then(|p| p.parent())
                .and_then(|p| p.parent())
        {
            candidates.push(root.join("skills"));
        }
        for dir in candidates {
            if dir.is_dir()
                && let Ok(catalog) = SkillCatalog::from_dir(&dir)
                && !catalog.skills().is_empty()
            {
                return Self {
                    backend: Backend::Fs(catalog),
                };
            }
        }
        Self {
            backend: Backend::Embedded(EmbeddedSkills::build()),
        }
    }

    #[must_use]
    pub fn embedded() -> Self {
        Self {
            backend: Backend::Embedded(EmbeddedSkills::build()),
        }
    }

    #[must_use]
    pub fn source_label(&self) -> &'static str {
        match &self.backend {
            Backend::Fs(_) => "filesystem",
            Backend::Embedded(_) => "embedded",
        }
    }

    #[must_use]
    #[tracing::instrument(level = "trace", skip_all)]
    pub fn list_skills(&self) -> ListSkillsResult {
        match &self.backend {
            Backend::Fs(cat) => cat.list_skills(),
            Backend::Embedded(emb) => ListSkillsResult::with_all_items(emb.skills.clone()),
        }
    }

    #[tracing::instrument(level = "trace", skip_all)]
    pub fn get_skill(&self, uri: &str) -> Result<GetSkillResult, McpError> {
        match &self.backend {
            Backend::Fs(cat) => cat.get_skill(uri),
            Backend::Embedded(emb) => emb
                .skills
                .iter()
                .find(|s| s.uri == uri)
                .map(|s| GetSkillResult::new(s.clone()))
                .ok_or_else(|| McpError::invalid_params(format!("unknown skill {uri}"), None)),
        }
    }

    #[tracing::instrument(level = "trace", skip_all)]
    pub fn read_resource_directory(
        &self,
        uri: &str,
    ) -> Result<ReadResourceDirectoryResult, McpError> {
        match &self.backend {
            Backend::Fs(cat) => cat.read_resource_directory(uri),
            Backend::Embedded(emb) => emb
                .directories
                .get(uri)
                .map(|children| ReadResourceDirectoryResult::with_all_items(children.clone()))
                .ok_or_else(|| McpError::invalid_params(format!("not a directory: {uri}"), None)),
        }
    }

    #[must_use]
    pub fn resources(&self) -> Vec<Resource> {
        match &self.backend {
            Backend::Fs(cat) => cat.resources(),
            Backend::Embedded(emb) => emb.listed.clone(),
        }
    }

    #[must_use]
    #[tracing::instrument(level = "trace", skip_all)]
    pub fn read_resource(&self, uri: &str) -> Option<ReadResourceResult> {
        match &self.backend {
            Backend::Fs(cat) => cat.read_resource(uri),
            Backend::Embedded(emb) => {
                let file = emb.files.get(uri)?;
                let text = std::str::from_utf8(file.bytes).ok()?;
                Some(ReadResourceResult::new(vec![
                    ResourceContents::text(text, file.uri).with_mime_type(MARKDOWN_MIME),
                ]))
            }
        }
    }

    /// Look up the declared SHA-256 digest and size for a `skill://` resource URI.
    #[must_use]
    pub fn file_manifest_entry(&self, uri: &str) -> Option<SkillResource> {
        let skills = self.list_skills().skills;
        for skill in skills {
            if let SkillResources::Files(files) = skill.resources
                && let Some(entry) = files.into_iter().find(|f| f.uri == uri)
            {
                return Some(entry);
            }
        }
        None
    }

    /// Structured payload consumed by the `ui://specter/skills-explorer.html` MCP App.
    #[must_use]
    pub fn skills_payload_json(&self) -> Value {
        let skills = self.list_skills().skills;
        let items: Vec<Value> = skills
            .into_iter()
            .map(|s| {
                json!({
                    "uri": s.uri,
                    "name": s.frontmatter.name,
                    "description": s.frontmatter.description,
                    "resources": s.resources,
                })
            })
            .collect();
        json!({
            "source": self.source_label(),
            "extension": rmcp::model::SKILLS_EXTENSION_ID,
            "directory_read": true,
            "skills": items,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmcp::model::validate_skills;

    #[test]
    fn embedded_skills_pass_sep2640_validation_and_sha256_verify() {
        let store = SpecterSkillStore::embedded();
        let list = store.list_skills();
        assert_eq!(list.skills.len(), 3);
        validate_skills(&list.skills).expect("all embedded skills satisfy SEP-2640 rules");

        for skill in &list.skills {
            let entry = store.get_skill(&skill.uri).expect("get_skill succeeds");
            assert_eq!(entry.skill.uri, skill.uri);
            if let SkillResources::Files(files) = &skill.resources {
                for f in files {
                    let res = store.read_resource(&f.uri).expect("resource readable");
                    let Some(ResourceContents::TextResourceContents { text, .. }) =
                        res.contents.first()
                    else {
                        panic!("expected text contents for {}", f.uri);
                    };
                    f.verify(text.as_bytes())
                        .expect("SHA-256 and size match manifest");
                }
            }
        }

        let err = store
            .get_skill("skill://does-not-exist/SKILL.md")
            .unwrap_err();
        assert_eq!(err.code.0, -32602);

        let dir = store
            .read_resource_directory("skill://specter-delivery")
            .expect("directory listing succeeds");
        assert!(dir.resources.iter().any(|r| r.name == "SKILL.md"));
        assert!(
            dir.resources
                .iter()
                .any(|r| r.name == "references" && r.is_directory())
        );
    }

    #[test]
    fn fs_catalog_loads_repo_skills_dir() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../skills");
        let cat = SkillCatalog::from_dir(&dir).expect("SkillCatalog loads repo skills/");
        let store = SpecterSkillStore {
            backend: Backend::Fs(cat),
        };
        let skills = store.list_skills().skills;
        assert_eq!(skills.len(), 3);
        validate_skills(&skills).expect("filesystem skills satisfy SEP-2640 rules");
        let children = store
            .read_resource_directory("skill://specter-security-gate")
            .expect("fs directory read works");
        assert!(children.resources.iter().any(|r| r.name == "SKILL.md"));
        assert!(
            children
                .resources
                .iter()
                .any(|r| r.name == "references" && r.is_directory())
        );
    }
}
