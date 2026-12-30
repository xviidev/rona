//! Engine selector DOM-style untuk pohon universal `Node` di Evetry / Rona v1.
//!
//! Mendukung:
//! - `#Nama` / `#uuid` (cocok dengan `node.name` atau `node.id`)
//! - `.role` (cocok dengan `node.role`)
//! - `tag` (`text`, `shape`, `image`, `video`, `audio`, `effect`, `transition`, `group`, `empty`, `*`)
//! - `[attr]` / `[attr=val]` / `[attr="val"]` (cocok dengan `visible`, `locked`, `name`, `role`, atau `extras` / `data-*`)
//! - Combinator: descendant (`A B`), direct child (`A > B`), serta daftar koma (`A, B`).

use rona_core::{Content, Node};
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Clone)]
struct AttrFilter {
    key: String,
    expected: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct SimpleSelector {
    tag: Option<String>,
    id_or_name: Option<String>,
    roles: Vec<String>,
    attrs: Vec<AttrFilter>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Combinator {
    Descendant,
    Child,
}

#[derive(Debug, Clone)]
struct SelectorChain {
    /// Urutan dari kiri ke kanan; `combinators[i]` menghubungkan `parts[i]` ke `parts[i + 1]`.
    parts: Vec<SimpleSelector>,
    combinators: Vec<Combinator>,
}

pub(crate) fn node_type_tag(node: &Node) -> &'static str {
    match &node.content {
        Content::Empty => {
            if node.children.is_empty() {
                "empty"
            } else {
                "group"
            }
        }
        Content::Shape { .. } => "shape",
        Content::Text(_) => "text",
        Content::Image { .. } => "image",
        Content::Video { .. } => "video",
        Content::Audio { .. } => "audio",
        Content::Effect(_) => "effect",
        Content::Transition(_) => "transition",
        Content::Composition { .. } => "composition",
    }
}

fn parse_simple_selector(raw: &str) -> Option<SimpleSelector> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut sel = SimpleSelector::default();

    while i < bytes.len() {
        match bytes[i] {
            b'*' => {
                sel.tag = Some("*".to_string());
                i += 1;
            }
            b'#' => {
                i += 1;
                let start = i;
                while i < bytes.len() && !matches!(bytes[i], b'.' | b'[' | b'#') {
                    i += 1;
                }
                let val = s[start..i].trim();
                if val.is_empty() {
                    return None;
                }
                sel.id_or_name = Some(val.to_string());
            }
            b'.' => {
                i += 1;
                let start = i;
                while i < bytes.len() && !matches!(bytes[i], b'.' | b'[' | b'#') {
                    i += 1;
                }
                let val = s[start..i].trim();
                if val.is_empty() {
                    return None;
                }
                sel.roles.push(val.to_string());
            }
            b'[' => {
                i += 1;
                let start = i;
                while i < bytes.len() && bytes[i] != b']' {
                    i += 1;
                }
                if i >= bytes.len() {
                    return None;
                }
                let inner = s[start..i].trim();
                i += 1; // skip ']'
                if inner.is_empty() {
                    return None;
                }
                if let Some((k, v)) = inner.split_once('=') {
                    let key = k.trim().to_string();
                    let val = v
                        .trim()
                        .trim_matches('"')
                        .trim_matches('\'')
                        .to_string();
                    sel.attrs.push(AttrFilter {
                        key,
                        expected: Some(val),
                    });
                } else {
                    sel.attrs.push(AttrFilter {
                        key: inner.to_string(),
                        expected: None,
                    });
                }
            }
            _ => {
                let start = i;
                while i < bytes.len() && !matches!(bytes[i], b'.' | b'[' | b'#') {
                    i += 1;
                }
                let val = s[start..i].trim().to_ascii_lowercase();
                if !val.is_empty() {
                    sel.tag = Some(val);
                }
            }
        }
    }

    Some(sel)
}

fn parse_selector_chain(raw: &str) -> Option<SelectorChain> {
    let mut parts = Vec::new();
    let mut combinators = Vec::new();
    let mut token = String::new();
    let mut pending_comb: Option<Combinator> = None;
    let mut in_bracket = false;
    let mut quote: Option<char> = None;

    let flush_token = |tok: &mut String,
                       parts: &mut Vec<SimpleSelector>,
                       combinators: &mut Vec<Combinator>,
                       pending_comb: &mut Option<Combinator>|
     -> bool {
        let trimmed = tok.trim();
        if trimmed.is_empty() {
            return true;
        }
        let Some(parsed) = parse_simple_selector(trimmed) else {
            return false;
        };
        if !parts.is_empty() {
            combinators.push(pending_comb.take().unwrap_or(Combinator::Descendant));
        } else {
            *pending_comb = None;
        }
        parts.push(parsed);
        tok.clear();
        true
    };

    for ch in raw.chars() {
        if let Some(q) = quote {
            token.push(ch);
            if ch == q {
                quote = None;
            }
            continue;
        }
        if in_bracket {
            token.push(ch);
            if ch == '"' || ch == '\'' {
                quote = Some(ch);
            } else if ch == ']' {
                in_bracket = false;
            }
            continue;
        }
        match ch {
            '[' => {
                in_bracket = true;
                token.push(ch);
            }
            '>' => {
                if !flush_token(&mut token, &mut parts, &mut combinators, &mut pending_comb) {
                    return None;
                }
                pending_comb = Some(Combinator::Child);
            }
            c if c.is_whitespace() => {
                if !token.is_empty() {
                    if !flush_token(&mut token, &mut parts, &mut combinators, &mut pending_comb) {
                        return None;
                    }
                    if pending_comb.is_none() {
                        pending_comb = Some(Combinator::Descendant);
                    }
                }
            }
            _ => token.push(ch),
        }
    }

    if !flush_token(&mut token, &mut parts, &mut combinators, &mut pending_comb) {
        return None;
    }
    if parts.is_empty() {
        return None;
    }
    Some(SelectorChain { parts, combinators })
}

fn parse_selector_list(raw: &str) -> Vec<SelectorChain> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_bracket = false;
    let mut quote: Option<char> = None;

    for ch in raw.chars() {
        if let Some(q) = quote {
            cur.push(ch);
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '[' => {
                in_bracket = true;
                cur.push(ch);
            }
            ']' => {
                in_bracket = false;
                cur.push(ch);
            }
            '"' | '\'' if in_bracket => {
                quote = Some(ch);
                cur.push(ch);
            }
            ',' if !in_bracket => {
                if let Some(chain) = parse_selector_chain(&cur) {
                    out.push(chain);
                }
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    if let Some(chain) = parse_selector_chain(&cur) {
        out.push(chain);
    }
    out
}

fn json_val_to_attr_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn read_node_attr(node: &Node, key: &str) -> Option<String> {
    match key {
        "visible" => Some(node.visible.to_string()),
        "locked" => Some(node.locked.to_string()),
        "name" => Some(node.name.clone()),
        "role" => node.role.clone(),
        "type" => Some(node_type_tag(node).to_string()),
        other => {
            if let Some(v) = node.extras.get(other) {
                Some(json_val_to_attr_str(v))
            } else if let Some(stripped) = other.strip_prefix("data-") {
                node.extras.get(stripped).map(json_val_to_attr_str)
            } else {
                None
            }
        }
    }
}

fn matches_simple(node: &Node, sel: &SimpleSelector) -> bool {
    if let Some(ref tag) = sel.tag {
        if tag != "*" {
            let actual = node_type_tag(node);
            let tag_ok = match tag.as_str() {
                "group" | "empty" => matches!(node.content, Content::Empty),
                other => actual == other,
            };
            if !tag_ok {
                return false;
            }
        }
    }
    if let Some(ref target) = sel.id_or_name {
        if node.name != *target && node.id.to_string() != *target {
            return false;
        }
    }
    for role in &sel.roles {
        if node.role.as_deref() != Some(role.as_str()) {
            return false;
        }
    }
    for attr in &sel.attrs {
        let Some(actual) = read_node_attr(node, &attr.key) else {
            return false;
        };
        if let Some(ref expected) = attr.expected {
            if actual != *expected {
                return false;
            }
        }
    }
    true
}

fn matches_chain_at_path(ancestors: &[&Node], chain: &SelectorChain) -> bool {
    let Some(target) = ancestors.last() else {
        return false;
    };
    let last_idx = chain.parts.len() - 1;
    if !matches_simple(target, &chain.parts[last_idx]) {
        return false;
    }
    if last_idx == 0 {
        return true;
    }
    match_chain_rec(ancestors, ancestors.len() - 1, chain, last_idx)
}

fn match_chain_rec(
    ancestors: &[&Node],
    node_pos: usize,
    chain: &SelectorChain,
    part_idx: usize,
) -> bool {
    if part_idx == 0 {
        return true;
    }
    let comb = chain.combinators[part_idx - 1];
    let prev_part = &chain.parts[part_idx - 1];
    match comb {
        Combinator::Child => {
            if node_pos == 0 {
                return false;
            }
            let parent_pos = node_pos - 1;
            matches_simple(ancestors[parent_pos], prev_part)
                && match_chain_rec(ancestors, parent_pos, chain, part_idx - 1)
        }
        Combinator::Descendant => {
            let mut p = node_pos;
            while p > 0 {
                p -= 1;
                if matches_simple(ancestors[p], prev_part)
                    && match_chain_rec(ancestors, p, chain, part_idx - 1)
                {
                    return true;
                }
            }
            false
        }
    }
}

fn collect_matches_rec<'a>(
    node: &'a Node,
    ancestors: &mut Vec<&'a Node>,
    chains: &[SelectorChain],
    include_self: bool,
    limit_one: bool,
    out: &mut Vec<Uuid>,
) {
    ancestors.push(node);
    if include_self && chains.iter().any(|c| matches_chain_at_path(ancestors, c)) {
        out.push(node.id);
        if limit_one {
            ancestors.pop();
            return;
        }
    }
    for child in &node.children {
        collect_matches_rec(child, ancestors, chains, true, limit_one, out);
        if limit_one && !out.is_empty() {
            break;
        }
    }
    ancestors.pop();
}

/// Mengembalikan `Uuid` node pertama di dalam subtree `scope_root` (tidak termasuk `scope_root` itu sendiri)
/// yang cocok dengan selector DOM-style.
pub(crate) fn query_selector(scope_root: &Node, selector: &str) -> Option<Uuid> {
    let chains = parse_selector_list(selector);
    if chains.is_empty() {
        return None;
    }
    let mut ancestors = Vec::new();
    let mut out = Vec::new();
    collect_matches_rec(scope_root, &mut ancestors, &chains, false, true, &mut out);
    out.into_iter().next()
}

/// Mengembalikan semua `Uuid` node di dalam subtree `scope_root` (tidak termasuk `scope_root` itu sendiri)
/// yang cocok dengan selector DOM-style dalam urutan *pre-order* (top-down).
pub(crate) fn query_selector_all(scope_root: &Node, selector: &str) -> Vec<Uuid> {
    let chains = parse_selector_list(selector);
    if chains.is_empty() {
        return Vec::new();
    }
    let mut ancestors = Vec::new();
    let mut out = Vec::new();
    collect_matches_rec(scope_root, &mut ancestors, &chains, false, false, &mut out);
    out
}

/// Mencari jalur ancestor dari `root` ke `target_id`.
pub(crate) fn find_ancestor_path<'a>(
    root: &'a Node,
    target_id: Uuid,
    out: &mut Vec<&'a Node>,
) -> bool {
    out.push(root);
    if root.id == target_id {
        return true;
    }
    for child in &root.children {
        if find_ancestor_path(child, target_id, out) {
            return true;
        }
    }
    out.pop();
    false
}

/// Mencari ancestor terdekat (termasuk node itu sendiri) yang cocok dengan selector (`node.closest(sel)`).
pub(crate) fn closest_ancestor(scene_root: &Node, target_id: Uuid, selector: &str) -> Option<Uuid> {
    let chains = parse_selector_list(selector);
    if chains.is_empty() {
        return None;
    }
    let mut path = Vec::new();
    if !find_ancestor_path(scene_root, target_id, &mut path) {
        return None;
    }
    for end in (1..=path.len()).rev() {
        let slice = &path[..end];
        if chains.iter().any(|c| matches_chain_at_path(slice, c)) {
            return Some(slice[end - 1].id);
        }
    }
    None
}
