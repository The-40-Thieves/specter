use std::collections::{HashMap, HashSet, VecDeque};
use uuid::Uuid;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RtmError {
    #[error("adding link {from} -> {to} would introduce a cycle in the RTM DAG")]
    CycleDetected { from: Uuid, to: Uuid },
}

/// Returns `true` if inserting directed edge `source -> target` into `edges` creates a cycle.
#[must_use]
pub fn would_create_cycle(edges: &[(Uuid, Uuid)], source: Uuid, target: Uuid) -> bool {
    if source == target {
        return true;
    }
    let mut adj: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for &(u, v) in edges {
        adj.entry(u).or_default().push(v);
    }
    // Cycle iff `source` is reachable from `target`.
    let mut visited = HashSet::new();
    let mut queue = VecDeque::from([target]);
    while let Some(node) = queue.pop_front() {
        if node == source {
            return true;
        }
        if visited.insert(node)
            && let Some(nexts) = adj.get(&node)
        {
            queue.extend(nexts.iter().copied());
        }
    }
    false
}

/// Compute all transitively downstream artifact IDs impacted when `changed` is edited.
///
/// Link direction convention: `(source = upstream, target = downstream)` or `derives_from`
/// callers pass normalized `(upstream, downstream)` pairs.
#[must_use]
pub fn compute_stale_downstream(
    changed: Uuid,
    upstream_to_downstream: &[(Uuid, Uuid)],
) -> Vec<Uuid> {
    let mut adj: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for &(up, down) in upstream_to_downstream {
        adj.entry(up).or_default().push(down);
    }
    let mut visited = HashSet::new();
    let mut out = Vec::new();
    let mut queue = VecDeque::from([changed]);
    visited.insert(changed);
    while let Some(node) = queue.pop_front() {
        if let Some(nexts) = adj.get(&node) {
            for &n in nexts {
                if visited.insert(n) {
                    out.push(n);
                    queue.push_back(n);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_cycles_and_cascades_stale() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let c = Uuid::from_u128(3);
        let d = Uuid::from_u128(4);
        let edges = vec![(a, b), (b, c), (c, d)];
        assert!(would_create_cycle(&edges, d, a));
        assert!(!would_create_cycle(&edges, a, d));
        let stale = compute_stale_downstream(b, &edges);
        assert_eq!(stale, vec![c, d]);
    }
}
