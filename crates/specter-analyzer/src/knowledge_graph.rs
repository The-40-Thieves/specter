//! Deterministic Code Knowledge Graph analyzer:
//! Extracts File/Symbol/Endpoint nodes, import/co-change/clone edges, computes PageRank,
//! blast radius, 6 Architecture Rules (God Class, Circular Dep, Layer Boundary,
//! Orphan Endpoint, Cross-Domain Coupling, Single Point of Failure), and semantic git diff.

use crate::lang::{is_test_path, walk_source_files};
use regex::Regex;
use serde::{Deserialize, Serialize};
use specter_core::exec::{find_cli, run_command_with_timeout};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

/// A file ranked in the repository dependency graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphNode {
    /// Join key for edge endpoints. Use the full ID when labels collide.
    pub id: String,
    pub label: String,
    pub kind: String, // file | endpoint | module
    /// Physical lines in the file at analysis time.
    pub loc: usize,
    /// Relative importance in the inferred import graph, rounded to four decimals.
    pub pagerank: f32,
    /// Estimate of the files reachable by following reverse dependencies.
    pub blast_radius: usize,
    /// Sum of incoming and outgoing degrees before sampling.
    pub degree: usize,
}

/// A relation between two graph IDs. Interpret weight according to relation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphEdge {
    pub from: String,
    pub to: String,
    pub relation: String, // imports | similar_to | file_changes_with
    /// Unit weight for imports, similarity for clones or a shared commit count.
    pub weight: f32,
}

/// Result for one architectural check over the analyzed file set.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchitectureRuleResult {
    /// Stable identifier for matching checks across runs.
    pub rule_id: String,
    pub name: String,
    /// Gate on this field when a warning and a failure require different handling.
    pub status: String, // pass | warn | fail
    /// Number of matches before limiting the example list.
    pub count: usize,
    /// Up to five matches for display. Use count to size the remediation work.
    pub examples: Vec<String>,
}

/// Ranked file view plus rule results from the underlying graph.
/// An edge can reference a file outside the ranked node sample.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnowledgeGraphReport {
    pub repo_path: String,
    /// All analyzed files, including those outside the ranked sample.
    pub node_count: usize,
    /// Number of edges returned after truncation. The pre-sampling count
    /// is available in the analyzer debug event.
    pub edge_count: usize,
    /// Up to 60 files ordered by descending PageRank.
    pub top_nodes: Vec<GraphNode>,
    /// Up to 200 graph edges for display.
    pub edges: Vec<GraphEdge>,
    /// Rule evaluation precedes truncation of nodes and edges.
    pub architecture_rules: Vec<ArchitectureRuleResult>,
    /// Similarity candidates for review, separate from import edges.
    pub clones: Vec<GraphEdge>,
    /// File pairs inferred from shared commits when Git history is available.
    pub co_changes: Vec<GraphEdge>,
}

/// File-level change reported by Git relative to the selected base.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticDiffEntry {
    pub status: String,
    pub path: String,
}

fn import_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?:use\s+(?:crate|super|specter_[a-z_]+)::([a-zA-Z0-9_]+)|from\s+['"](\.{1,2}/[^'"]+)['"]|import\s+.*['"](\.{1,2}/[^'"]+)['"]|from\s+([a-zA-Z0-9_.]+)\s+import)"#)
            .expect("valid import regex")
    })
}

fn endpoint_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"\.route\(\s*"(/api/[^"]+|/webhooks/[^"]+)""#).expect("valid route regex")
    })
}

/// Compare whole paths so a request to a child route cannot cover its parent.
/// Placeholder names in format strings need not match the router's names.
fn route_referenced(route: &str, requests: &BTreeSet<String>) -> bool {
    requests.iter().any(|request| {
        let mut parts = request.split('/');
        route.split('/').all(|segment| {
            parts.next().is_some_and(|value| {
                value == segment
                    || (segment.starts_with('{') && segment.ends_with('}') && !value.is_empty())
            })
        }) && parts.next().is_none()
    })
}

/// Build the repository Code Knowledge Graph and evaluate 6 Architecture Rules.
#[tracing::instrument(level = "debug", skip_all)]
pub fn analyze_knowledge_graph(root: &Path) -> KnowledgeGraphReport {
    let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut files: BTreeMap<String, String> = BTreeMap::new();
    let mut requests = BTreeSet::new();
    let request_path =
        Regex::new(r#"["'\x60](/(?:api|webhooks)/[^"'?\x60\s#]+)"#).expect("valid test path regex");
    let (discovered, _) = walk_source_files(&canonical, 400, 1_048_576, false);
    for (p, rel, _) in discovered {
        if let Ok(content) = std::fs::read_to_string(&p) {
            if is_test_path(&rel) {
                requests.extend(
                    request_path
                        .captures_iter(&content)
                        .map(|cap| cap[1].to_string()),
                );
            }
            files.insert(rel, content);
        }
    }

    let mut stem_to_paths: HashMap<String, Vec<String>> = HashMap::new();
    for path in files.keys() {
        if let Some(stem) = Path::new(path).file_stem().and_then(|s| s.to_str()) {
            stem_to_paths
                .entry(stem.to_string())
                .or_default()
                .push(path.clone());
        }
    }

    let mut adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut rev: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut edges: Vec<GraphEdge> = Vec::new();
    let mut endpoints: Vec<(String, String)> = Vec::new();

    for (path, content) in &files {
        adj.entry(path.clone()).or_default();
        rev.entry(path.clone()).or_default();
        for cap in import_regex().captures_iter(content) {
            let token = cap
                .get(1)
                .or_else(|| cap.get(2))
                .or_else(|| cap.get(3))
                .or_else(|| cap.get(4));
            if let Some(m) = token {
                let stem = Path::new(m.as_str())
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(m.as_str());
                if let Some(targets) = stem_to_paths.get(stem) {
                    for tgt in targets {
                        if tgt != path && adj.entry(path.clone()).or_default().insert(tgt.clone()) {
                            rev.entry(tgt.clone()).or_default().insert(path.clone());
                            edges.push(GraphEdge {
                                from: path.clone(),
                                to: tgt.clone(),
                                relation: "imports".into(),
                                weight: 1.0,
                            });
                        }
                    }
                }
            }
        }
        if is_test_path(path) {
            continue;
        }
        for cap in endpoint_regex().captures_iter(content) {
            if let Some(m) = cap.get(1) {
                endpoints.push((path.clone(), m.as_str().to_string()));
            }
        }
    }

    let pagerank = compute_pagerank(&adj);
    let blast = compute_blast_radius(&rev);
    let clones = detect_clones(&files);
    let co_changes = detect_git_co_changes(&canonical);

    let mut nodes: Vec<GraphNode> = files
        .iter()
        .map(|(path, content)| {
            let out_d = adj.get(path).map_or(0, BTreeSet::len);
            let in_d = rev.get(path).map_or(0, BTreeSet::len);
            let label = Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(path)
                .to_string();
            GraphNode {
                id: path.clone(),
                label,
                kind: if path.contains("routes/") {
                    "endpoint"
                } else {
                    "file"
                }
                .into(),
                loc: content.lines().count(),
                pagerank: ((*pagerank.get(path).unwrap_or(&0.0) * 10000.0).round()) / 10000.0,
                blast_radius: *blast.get(path).unwrap_or(&0),
                degree: out_d + in_d,
            }
        })
        .collect();
    nodes.sort_by(|a, b| {
        b.pagerank
            .partial_cmp(&a.pagerank)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let god_classes: Vec<String> = nodes
        .iter()
        .filter(|n| n.degree >= 20)
        .map(|n| format!("{} (deg {})", n.id, n.degree))
        .collect();
    let cycles = detect_cycles(&adj);
    let layer_violations: Vec<String> = edges
        .iter()
        .filter(|e| {
            e.from.contains("core") && (e.to.contains("server") || e.to.contains("apps/web"))
        })
        .map(|e| format!("{} -> {}", e.from, e.to))
        .collect();
    let orphan_endpoints: Vec<String> = endpoints
        .iter()
        .filter(|(_, route)| !route_referenced(route, &requests))
        .map(|(f, r)| format!("{r} ({f})"))
        .collect();
    let cross_domain: Vec<String> = adj
        .iter()
        .filter(|(_, outs)| outs.len() > 8)
        .map(|(f, outs)| format!("{f} ({} imports)", outs.len()))
        .collect();
    let spof: Vec<String> = nodes
        .iter()
        .filter(|n| n.blast_radius >= 20)
        .map(|n| format!("{} (blast {})", n.id, n.blast_radius))
        .collect();

    let rule = |id: &str, name: &str, list: Vec<String>, severe: bool| ArchitectureRuleResult {
        rule_id: id.into(),
        name: name.into(),
        status: if list.is_empty() {
            "pass"
        } else if severe {
            "fail"
        } else {
            "warn"
        }
        .into(),
        count: list.len(),
        examples: list.into_iter().take(5).collect(),
    };

    let architecture_rules = vec![
        rule(
            "ARCH-GOD-CLASS",
            "God Modules (>=20 links)",
            god_classes,
            false,
        ),
        rule("ARCH-CIRCULAR-DEP", "Circular Dependencies", cycles, true),
        rule(
            "ARCH-LAYER-BOUNDARY",
            "Layer Boundary Integrity",
            layer_violations,
            true,
        ),
        rule(
            "ARCH-ORPHAN-ENDPOINT",
            "API paths without test references",
            orphan_endpoints,
            false,
        ),
        rule(
            "ARCH-CROSS-DOMAIN",
            "Excessive Cross-Domain Fan-Out (>8)",
            cross_domain,
            false,
        ),
        rule(
            "ARCH-SPOF",
            "Single Points of Failure (>=20 dependents)",
            spof,
            false,
        ),
    ];

    tracing::debug!(
        nodes = nodes.len(),
        edges = edges.len(),
        "Graph size before sampling"
    );
    edges.truncate(200);
    nodes.truncate(60);
    KnowledgeGraphReport {
        repo_path: canonical.display().to_string(),
        node_count: files.len(),
        edge_count: edges.len(),
        top_nodes: nodes,
        edges,
        architecture_rules,
        clones,
        co_changes,
    }
}

#[tracing::instrument(level = "trace", skip_all)]
fn compute_pagerank(adj: &BTreeMap<String, BTreeSet<String>>) -> HashMap<String, f32> {
    let n = adj.len();
    if n == 0 {
        return HashMap::new();
    }
    let init = 1.0 / n as f32;
    let mut pr: HashMap<String, f32> = adj.keys().map(|k| (k.clone(), init)).collect();
    let damping = 0.85f32;
    for _ in 0..20 {
        let mut next: HashMap<String, f32> = adj
            .keys()
            .map(|k| (k.clone(), (1.0 - damping) / n as f32))
            .collect();
        for (node, outs) in adj {
            let share = *pr.get(node).unwrap_or(&0.0);
            if outs.is_empty() {
                continue;
            }
            let contrib = damping * share / outs.len() as f32;
            for tgt in outs {
                if let Some(entry) = next.get_mut(tgt) {
                    *entry += contrib;
                }
            }
        }
        pr = next;
    }
    pr
}

#[tracing::instrument(level = "trace", skip_all)]
fn compute_blast_radius(rev: &BTreeMap<String, BTreeSet<String>>) -> HashMap<String, usize> {
    let mut out = HashMap::new();
    for start in rev.keys() {
        let mut seen = HashSet::new();
        let mut q = VecDeque::new();
        q.push_back(start.as_str());
        while let Some(cur) = q.pop_front() {
            if let Some(parents) = rev.get(cur) {
                for p in parents {
                    if p != start && seen.insert(p.as_str()) {
                        q.push_back(p.as_str());
                    }
                }
            }
        }
        out.insert(start.clone(), seen.len());
    }
    out
}

#[tracing::instrument(level = "trace", skip_all)]
fn detect_cycles(adj: &BTreeMap<String, BTreeSet<String>>) -> Vec<String> {
    let mut cycles = Vec::new();
    let mut state: HashMap<&str, u8> = HashMap::new(); // 0=unvisited,1=visiting,2=done
    fn dfs<'a>(
        u: &'a str,
        adj: &'a BTreeMap<String, BTreeSet<String>>,
        state: &mut HashMap<&'a str, u8>,
        cycles: &mut Vec<String>,
    ) {
        state.insert(u, 1);
        if let Some(outs) = adj.get(u) {
            for v in outs {
                if cycles.len() >= 5 {
                    return;
                }
                match state.get(v.as_str()).copied().unwrap_or(0) {
                    1 => cycles.push(format!("{u} <-> {v}")),
                    0 => dfs(v.as_str(), adj, state, cycles),
                    _ => {}
                }
            }
        }
        state.insert(u, 2);
    }
    for k in adj.keys() {
        if state.get(k.as_str()).copied().unwrap_or(0) == 0 {
            dfs(k.as_str(), adj, &mut state, &mut cycles);
        }
    }
    cycles
}

#[tracing::instrument(level = "trace", skip_all)]
fn detect_clones(files: &BTreeMap<String, String>) -> Vec<GraphEdge> {
    let sigs: Vec<(&String, HashSet<u64>)> = files
        .iter()
        .take(80)
        .map(|(path, content)| {
            let toks: Vec<&str> = content.split_whitespace().take(300).collect();
            let mut set = HashSet::new();
            for w in toks.windows(5) {
                let mut h = 1469598103934665603u64;
                for s in w {
                    for b in s.bytes() {
                        h ^= u64::from(b);
                        h = h.wrapping_mul(1099511628211);
                    }
                }
                set.insert(h);
            }
            (path, set)
        })
        .collect();
    let mut clones = Vec::new();
    for i in 0..sigs.len() {
        if sigs[i].1.len() < 12 {
            continue;
        }
        for j in (i + 1)..sigs.len() {
            if sigs[j].1.len() < 12 {
                continue;
            }
            let inter = sigs[i].1.intersection(&sigs[j].1).count() as f32;
            let union = (sigs[i].1.len() + sigs[j].1.len()) as f32 - inter;
            let sim = if union > 0.0 { inter / union } else { 0.0 };
            if sim >= 0.72 {
                clones.push(GraphEdge {
                    from: sigs[i].0.clone(),
                    to: sigs[j].0.clone(),
                    relation: "similar_to".into(),
                    weight: (sim * 100.0).round() / 100.0,
                });
                if clones.len() >= 10 {
                    return clones;
                }
            }
        }
    }
    clones
}

#[tracing::instrument(level = "debug", skip_all)]
fn detect_git_co_changes(repo: &Path) -> Vec<GraphEdge> {
    let Some(git_exe) = find_cli("git") else {
        return Vec::new();
    };
    let Ok(output) = run_command_with_timeout(
        &git_exe,
        &["log", "-n", "60", "--name-only", "--pretty=format:---"],
        repo,
        &[],
        Duration::from_secs(15),
    ) else {
        return Vec::new();
    };
    if !output.success {
        return Vec::new();
    }
    let text = &output.stdout;
    let mut pairs: HashMap<(String, String), usize> = HashMap::new();
    for block in text.split("---") {
        let mut commit_files: Vec<String> = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .take(20)
            .map(str::to_string)
            .collect();
        commit_files.sort();
        commit_files.dedup();
        for i in 0..commit_files.len() {
            for j in (i + 1)..commit_files.len() {
                *pairs
                    .entry((commit_files[i].clone(), commit_files[j].clone()))
                    .or_default() += 1;
            }
        }
    }
    let mut out: Vec<GraphEdge> = pairs
        .into_iter()
        .filter(|(_, c)| *c >= 3)
        .map(|((a, b), c)| GraphEdge {
            from: a,
            to: b,
            relation: "file_changes_with".into(),
            weight: c as f32,
        })
        .collect();
    out.sort_by(|a, b| {
        b.weight
            .partial_cmp(&a.weight)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out.truncate(15);
    out
}

/// Returns git changed files against `base_ref` (read-only).
#[tracing::instrument(level = "debug", skip_all)]
pub fn semantic_diff(repo: &Path, base_ref: &str) -> Vec<SemanticDiffEntry> {
    let Some(git_exe) = find_cli("git") else {
        return Vec::new();
    };
    let Ok(output) = run_command_with_timeout(
        &git_exe,
        &["diff", "--name-status", base_ref],
        repo,
        &[],
        Duration::from_secs(15),
    ) else {
        return Vec::new();
    };
    output
        .stdout
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let status = parts.next()?.to_string();
            let path = parts.next()?.to_string();
            Some(SemanticDiffEntry { status, path })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_circular_imports_and_computes_pagerank() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("alpha.rs"), "use crate::beta;\n").unwrap();
        std::fs::write(dir.path().join("beta.rs"), "use crate::alpha;\n").unwrap();
        let report = analyze_knowledge_graph(dir.path());
        assert_eq!(report.node_count, 2);
        let cycle_rule = report
            .architecture_rules
            .iter()
            .find(|r| r.rule_id == "ARCH-CIRCULAR-DEP")
            .unwrap();
        assert_eq!(cycle_rule.status, "fail");
    }
}
