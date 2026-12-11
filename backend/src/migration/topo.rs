use std::collections::{HashMap, HashSet, VecDeque};

use crate::core::schema::NormalizedTable;

#[derive(Debug, Clone)]
pub struct TopoOrderResult {
    /// Table names ordered from parent (referenced) to child (referencing).
    pub ordered_tables: Vec<String>,
    /// Any strongly-connected components with >= 2 tables or self-referencing FKs.
    pub cyclic_groups: Vec<Vec<String>>,
}

/// Computes topological dependency order via Kahn's algorithm and detects FK cycles via Tarjan's SCC.
pub struct DependencyGraph;

impl DependencyGraph {
    pub fn sort_tables(tables: &[&NormalizedTable]) -> TopoOrderResult {
        let selected: HashSet<&str> = tables.iter().map(|t| t.name.as_str()).collect();
        let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut in_degree: HashMap<&str, usize> = HashMap::new();

        for t in tables {
            adj.entry(t.name.as_str()).or_default();
            in_degree.entry(t.name.as_str()).or_insert(0);
        }

        // Edge: parent -> child (parent must be loaded before child in DATA_ONLY / TRUNCATE_AND_LOAD)
        for t in tables {
            let child = t.name.as_str();
            let mut seen_parents = HashSet::new();
            for fk in &t.foreign_keys {
                let parent = fk.referenced_table.as_str();
                if parent != child && selected.contains(parent) && seen_parents.insert(parent) {
                    adj.entry(parent).or_default().push(child);
                    *in_degree.entry(child).or_insert(0) += 1;
                }
            }
        }

        // Kahn's algorithm
        let mut queue: VecDeque<&str> = in_degree
            .iter()
            .filter_map(|(&name, &deg)| if deg == 0 { Some(name) } else { None })
            .collect();
        // Sort initial queue deterministically
        let mut initial: Vec<&str> = queue.drain(..).collect();
        initial.sort_unstable();
        queue.extend(initial);

        let mut ordered = Vec::with_capacity(tables.len());
        while let Some(node) = queue.pop_front() {
            ordered.push(node.to_string());
            if let Some(children) = adj.get(node) {
                let mut ready = Vec::new();
                for &child in children {
                    if let Some(deg) = in_degree.get_mut(child) {
                        *deg -= 1;
                        if *deg == 0 {
                            ready.push(child);
                        }
                    }
                }
                ready.sort_unstable();
                queue.extend(ready);
            }
        }

        // Append any remaining nodes (part of cycles) deterministically
        if ordered.len() < tables.len() {
            let placed: HashSet<String> = ordered.iter().cloned().collect();
            let mut rest: Vec<String> = tables
                .iter()
                .map(|t| t.name.clone())
                .filter(|n| !placed.contains(n))
                .collect();
            rest.sort();
            ordered.extend(rest);
        }

        // Tarjan SCC for cycle detection
        let cyclic_groups = find_cyclic_sccs(tables, &selected);

        TopoOrderResult {
            ordered_tables: ordered,
            cyclic_groups,
        }
    }
}

fn find_cyclic_sccs(tables: &[&NormalizedTable], selected: &HashSet<&str>) -> Vec<Vec<String>> {
    struct State<'a> {
        index: usize,
        indices: HashMap<&'a str, usize>,
        lowlink: HashMap<&'a str, usize>,
        stack: Vec<&'a str>,
        on_stack: HashSet<&'a str>,
        sccs: Vec<Vec<String>>,
        adj: HashMap<&'a str, Vec<&'a str>>,
    }

    fn strongconnect<'a>(v: &'a str, st: &mut State<'a>) {
        st.indices.insert(v, st.index);
        st.lowlink.insert(v, st.index);
        st.index += 1;
        st.stack.push(v);
        st.on_stack.insert(v);

        let neighbors = st.adj.get(v).cloned().unwrap_or_default();
        for w in neighbors {
            if !st.indices.contains_key(w) {
                strongconnect(w, st);
                let lw = st.lowlink[w];
                let lv = st.lowlink.get_mut(v).unwrap();
                if lw < *lv {
                    *lv = lw;
                }
            } else if st.on_stack.contains(w) {
                let iw = st.indices[w];
                let lv = st.lowlink.get_mut(v).unwrap();
                if iw < *lv {
                    *lv = iw;
                }
            }
        }

        if st.lowlink[v] == st.indices[v] {
            let mut component = Vec::new();
            while let Some(w) = st.stack.pop() {
                st.on_stack.remove(w);
                component.push(w.to_string());
                if w == v {
                    break;
                }
            }
            if component.len() > 1 {
                component.sort();
                st.sccs.push(component);
            }
        }
    }

    let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut self_loops = Vec::new();
    for t in tables {
        let v = t.name.as_str();
        let mut edges = Vec::new();
        for fk in &t.foreign_keys {
            let p = fk.referenced_table.as_str();
            if p == v {
                self_loops.push(vec![v.to_string()]);
            } else if selected.contains(p) {
                edges.push(p);
            }
        }
        adj.insert(v, edges);
    }

    let mut st = State {
        index: 0,
        indices: HashMap::new(),
        lowlink: HashMap::new(),
        stack: Vec::new(),
        on_stack: HashSet::new(),
        sccs: Vec::new(),
        adj,
    };

    for t in tables {
        let v = t.name.as_str();
        if !st.indices.contains_key(v) {
            strongconnect(v, &mut st);
        }
    }

    st.sccs.extend(self_loops);
    st.sccs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::schema::ForeignKeyDef;

    fn mk_table(name: &str, refs: &[&str]) -> NormalizedTable {
        NormalizedTable {
            schema: "public".into(),
            name: name.into(),
            columns: vec![],
            primary_key: None,
            foreign_keys: refs
                .iter()
                .enumerate()
                .map(|(i, r)| ForeignKeyDef {
                    name: format!("fk_{name}_{i}"),
                    columns: vec!["id".into()],
                    referenced_schema: "public".into(),
                    referenced_table: (*r).into(),
                    referenced_columns: vec!["id".into()],
                    on_delete: None,
                    on_update: None,
                })
                .collect(),
            indexes: vec![],
            row_count_estimate: None,
            size_bytes: None,
            auto_increment_value: None,
            charset: None,
            collation: None,
        }
    }

    #[test]
    fn test_topo_sort_and_cycle_detection() {
        let users = mk_table("users", &[]);
        let orders = mk_table("orders", &["users"]);
        let a = mk_table("a", &["b"]);
        let b = mk_table("b", &["a"]);

        let res = DependencyGraph::sort_tables(&[&orders, &users, &a, &b]);
        let pos_users = res
            .ordered_tables
            .iter()
            .position(|x| x == "users")
            .unwrap();
        let pos_orders = res
            .ordered_tables
            .iter()
            .position(|x| x == "orders")
            .unwrap();
        assert!(pos_users < pos_orders);
        assert_eq!(
            res.cyclic_groups,
            vec![vec!["a".to_string(), "b".to_string()]]
        );
    }
}
