//! Tree-sitter symbol-level Code Knowledge Graph with call-edge resolution,
//! reverse-BFS blast radius, dead-symbol detection, and optional SCIP JSON ingestion.

use crate::lang::walk_source_files;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;
use tree_sitter::{Node, Parser};

const MAX_FILES: usize = 400;
const MAX_FILE_BYTES: u64 = 524_288;

/// Definition discovered by the parser or supplied by a SCIP index.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolNode {
    /// Graph identifier used to distinguish symbols that share a name.
    pub id: String,
    pub name: String,
    pub kind: String, // function | method | struct | class | trait | interface | scip_symbol
    /// Source location used by clients for navigation.
    pub file: String,
    pub line: usize,
    /// Distinct incoming neighbors, independent of call-site frequency.
    pub callers: usize,
    /// Distinct outgoing neighbors in the inferred graph.
    pub callees: usize,
    /// Estimated impact along reverse paths, including indirect callers.
    pub blast_radius: usize,
}

/// A deduplicated pair of symbol IDs. Repeated calls share an edge.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolEdge {
    pub from: String,
    pub to: String,
    /// Distinguishes parser-inferred calls from index references.
    pub kind: String, // calls | scip_ref
}

/// Symbol-level analysis with separate samples for impact and dead-code review.
/// Dynamic dispatch and external callers can be absent from the graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolGraphReport {
    pub repo_path: String,
    /// Definition count before selecting the ranked sample.
    pub symbol_count: usize,
    /// Unique edges before sampling. This can exceed the returned edge list.
    pub edge_count: usize,
    /// Whether the optional SCIP JSON index contributed to this analysis.
    pub scip_imported: bool,
    /// How many symbols the index reader reported.
    pub scip_symbols: usize,
    /// Up to 50 symbols ranked by blast radius, breaking ties by caller count.
    pub top_symbols: Vec<SymbolNode>,
    /// Up to 40 functions or methods with no known callers, excluding recognized
    /// tests and entry points. Check for external uses before removing a candidate.
    pub dead_symbols: Vec<SymbolNode>,
    /// Up to 200 edges. Endpoints can fall outside both symbol samples.
    pub edges: Vec<SymbolEdge>,
}

struct RawSymbol {
    id: String,
    name: String,
    kind: String,
    file: String,
    line: usize,
    is_entry_or_test: bool,
    calls: Vec<String>,
}

fn is_entry_name(name: &str, file: &str) -> bool {
    matches!(
        name,
        "main"
            | "new"
            | "default"
            | "from"
            | "fmt"
            | "build"
            | "run"
            | "render"
            | "Page"
            | "Layout"
    ) || name.starts_with("test_")
        || name.starts_with("handle_")
        || name.starts_with("cmd_")
        || name.starts_with("specter_")
        || file.contains("/tests/")
        || file.contains("tests/")
        || file.ends_with("/page.tsx")
        || file.ends_with("/layout.tsx")
        || file.ends_with("/route.ts")
        || file.ends_with("/mod.rs")
        || file.ends_with("/lib.rs")
}

fn collect_calls(node: Node<'_>, src: &[u8], out: &mut Vec<String>) {
    let kind = node.kind();
    if (kind == "call_expression" || kind == "call")
        && let Some(callee) = node.child_by_field_name("function")
    {
        let text = callee.utf8_text(src).unwrap_or_default();
        let ident = text
            .rsplit(['.', ':', ' '])
            .next()
            .unwrap_or(text)
            .trim_matches(|c: char| !c.is_alphanumeric() && c != '_');
        if ident.len() >= 2 && ident.chars().all(|c| c.is_alphanumeric() || c == '_') {
            out.push(ident.to_string());
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_calls(child, src, out);
    }
}

fn extract_symbols(node: Node<'_>, src: &[u8], rel: &str, out: &mut Vec<RawSymbol>) {
    let nk = node.kind();
    let sym_kind = match nk {
        "function_item" | "function_declaration" | "function_definition" => Some("function"),
        "method_definition" | "method_declaration" => Some("method"),
        "struct_item" => Some("struct"),
        "class_declaration" | "class_definition" => Some("class"),
        "trait_item" => Some("trait"),
        "interface_declaration" => Some("interface"),
        _ => None,
    };
    if let Some(kind_label) = sym_kind
        && let Some(name_node) = node.child_by_field_name("name")
    {
        let name = name_node
            .utf8_text(src)
            .unwrap_or_default()
            .trim()
            .to_string();
        if !name.is_empty() {
            let line = node.start_position().row + 1;
            let mut calls = Vec::new();
            if let Some(body) = node.child_by_field_name("body") {
                collect_calls(body, src, &mut calls);
            }
            out.push(RawSymbol {
                id: format!("{rel}::{name}"),
                is_entry_or_test: is_entry_name(&name, rel),
                name,
                kind: kind_label.to_string(),
                file: rel.to_string(),
                line,
                calls,
            });
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        extract_symbols(child, src, rel, out);
    }
}

/// Optional SCIP JSON index ingestion (`index.scip.json` or `.specter/scip.json`).
#[tracing::instrument(level = "debug", skip_all)]
fn ingest_scip_json(root: &Path) -> (bool, Vec<RawSymbol>, Vec<SymbolEdge>) {
    let candidates = [
        root.join("index.scip.json"),
        root.join(".specter/scip.json"),
    ];
    let Some(path) = candidates.into_iter().find(|p| p.is_file()) else {
        return (false, Vec::new(), Vec::new());
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return (false, Vec::new(), Vec::new());
    };
    let Ok(doc) = serde_json::from_str::<Value>(&raw) else {
        return (false, Vec::new(), Vec::new());
    };
    let mut syms = Vec::new();
    let mut edges = Vec::new();
    if let Some(docs) = doc.get("documents").and_then(Value::as_array) {
        for d in docs {
            let rel = d
                .get("relative_path")
                .and_then(Value::as_str)
                .unwrap_or("scip");
            if let Some(symbols) = d.get("symbols").and_then(Value::as_array) {
                for s in symbols.iter().take(200) {
                    let sym_id = s.get("symbol").and_then(Value::as_str).unwrap_or("");
                    if sym_id.is_empty() {
                        continue;
                    }
                    let short = sym_id
                        .rsplit(['/', '#', '.'])
                        .find(|p| !p.is_empty())
                        .unwrap_or(sym_id);
                    syms.push(RawSymbol {
                        id: sym_id.to_string(),
                        name: short.to_string(),
                        kind: "scip_symbol".into(),
                        file: rel.to_string(),
                        line: 1,
                        is_entry_or_test: false,
                        calls: Vec::new(),
                    });
                    if let Some(rels) = s.get("relationships").and_then(Value::as_array) {
                        for r in rels {
                            if let Some(target) = r.get("symbol").and_then(Value::as_str) {
                                edges.push(SymbolEdge {
                                    from: sym_id.to_string(),
                                    to: target.to_string(),
                                    kind: "scip_ref".into(),
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    (true, syms, edges)
}

fn bfs_blast_radius(start: &str, rev: &BTreeMap<String, BTreeSet<String>>) -> usize {
    let mut visited: HashSet<String> = HashSet::new();
    let mut queue = VecDeque::new();
    queue.push_back(start.to_string());
    visited.insert(start.to_string());
    while let Some(cur) = queue.pop_front() {
        if let Some(callers) = rev.get(&cur) {
            for c in callers {
                if visited.insert(c.clone()) {
                    queue.push_back(c.clone());
                }
            }
        }
    }
    visited.len().saturating_sub(1)
}

/// Build a Tree-sitter symbol-level call graph (plus optional SCIP JSON ingestion).
#[tracing::instrument(level = "debug", skip_all)]
pub fn analyze_symbol_graph(root: &Path) -> SymbolGraphReport {
    let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut raw_syms: Vec<RawSymbol> = Vec::new();
    let (files, _) = walk_source_files(&canonical, MAX_FILES, MAX_FILE_BYTES, false);
    for (p, rel, lang) in files {
        let Ok(src) = std::fs::read_to_string(&p) else {
            continue;
        };
        let mut parser = Parser::new();
        if parser.set_language(&lang.ts_language()).is_ok()
            && let Some(tree) = parser.parse(src.as_bytes(), None)
        {
            extract_symbols(tree.root_node(), src.as_bytes(), &rel, &mut raw_syms);
        }
    }

    let (scip_imported, scip_syms, scip_edges) = ingest_scip_json(&canonical);
    let scip_count = scip_syms.len();
    raw_syms.extend(scip_syms);

    let mut name_to_ids: HashMap<String, Vec<String>> = HashMap::new();
    let mut all_ids: HashSet<String> = HashSet::new();
    for s in &raw_syms {
        if all_ids.insert(s.id.clone()) {
            name_to_ids
                .entry(s.name.clone())
                .or_default()
                .push(s.id.clone());
        }
    }

    let mut adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut rev: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut edges: Vec<SymbolEdge> = Vec::new();
    let mut edge_seen: HashSet<(String, String)> = HashSet::new();

    for s in &raw_syms {
        for callee_name in &s.calls {
            if let Some(targets) = name_to_ids.get(callee_name) {
                for t in targets {
                    if t != &s.id && edge_seen.insert((s.id.clone(), t.clone())) {
                        adj.entry(s.id.clone()).or_default().insert(t.clone());
                        rev.entry(t.clone()).or_default().insert(s.id.clone());
                        edges.push(SymbolEdge {
                            from: s.id.clone(),
                            to: t.clone(),
                            kind: "calls".into(),
                        });
                    }
                }
            }
        }
    }
    for e in scip_edges {
        if edge_seen.insert((e.from.clone(), e.to.clone())) {
            adj.entry(e.from.clone()).or_default().insert(e.to.clone());
            rev.entry(e.to.clone()).or_default().insert(e.from.clone());
            edges.push(e);
        }
    }

    let mut nodes: Vec<SymbolNode> = raw_syms
        .iter()
        .map(|s| SymbolNode {
            id: s.id.clone(),
            name: s.name.clone(),
            kind: s.kind.clone(),
            file: s.file.clone(),
            line: s.line,
            callers: rev.get(&s.id).map_or(0, BTreeSet::len),
            callees: adj.get(&s.id).map_or(0, BTreeSet::len),
            blast_radius: bfs_blast_radius(&s.id, &rev),
        })
        .collect();

    let dead_symbols: Vec<SymbolNode> = nodes
        .iter()
        .zip(raw_syms.iter())
        .filter(|(n, r)| {
            n.callers == 0
                && !r.is_entry_or_test
                && matches!(r.kind.as_str(), "function" | "method")
        })
        .map(|(n, _)| n.clone())
        .take(40)
        .collect();

    nodes.sort_by(|a, b| {
        b.blast_radius
            .cmp(&a.blast_radius)
            .then_with(|| b.callers.cmp(&a.callers))
    });
    let symbol_count = nodes.len();
    let edge_count = edges.len();
    tracing::debug!(
        symbol_count,
        edge_count,
        "Symbol graph size before sampling"
    );
    nodes.truncate(50);
    edges.truncate(200);

    SymbolGraphReport {
        repo_path: canonical.display().to_string(),
        symbol_count,
        edge_count,
        scip_imported,
        scip_symbols: scip_count,
        top_symbols: nodes,
        dead_symbols,
        edges,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_symbols_calls_blast_radius_dead_code_and_scip() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("core.rs"),
            "fn leaf_helper() {}\nfn mid() { leaf_helper(); }\npub fn unused_fn() {}\nfn main() { mid(); }\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("app.ts"),
            "export function renderView() { helperTs(); }\nfunction helperTs() {}\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("index.scip.json"),
            r#"{"documents":[{"relative_path":"core.rs","symbols":[{"symbol":"scip-rust core leaf","relationships":[{"symbol":"core.rs::leaf_helper"}]}]}]}"#,
        )
        .unwrap();

        let rep = analyze_symbol_graph(dir.path());
        assert!(rep.symbol_count >= 6);
        assert!(rep.scip_imported);
        assert_eq!(rep.scip_symbols, 1);

        let leaf = rep
            .top_symbols
            .iter()
            .find(|s| s.name == "leaf_helper")
            .unwrap();
        assert!(
            leaf.blast_radius >= 2,
            "expected leaf_helper blast >= 2, got {}",
            leaf.blast_radius
        );
        assert!(rep.dead_symbols.iter().any(|s| s.name == "unused_fn"));
    }
}
