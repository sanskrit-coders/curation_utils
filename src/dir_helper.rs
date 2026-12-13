//! Port of `curation_utils.dir_helper`: nested directory trees built from
//! indented lines, with ordinal prefixing, regularisation and dir creation.

use std::fs;
use std::io;
use std::path::Path;

use indexmap::IndexMap;
use serde::Serialize;

use crate::transliteration;
use crate::Result;

/// Nested tree node: ordered map of child name -> child node.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Node(pub IndexMap<String, Node>);

impl std::ops::Deref for Node {
  type Target = IndexMap<String, Node>;
  fn deref(&self) -> &Self::Target {
    &self.0
  }
}

impl std::ops::DerefMut for Node {
  fn deref_mut(&mut self) -> &mut Self::Target {
    &mut self.0
  }
}

impl std::ops::Index<&str> for Node {
  type Output = Node;
  fn index(&self, key: &str) -> &Node {
    &self.0[key]
  }
}

impl std::ops::IndexMut<&str> for Node {
  fn index_mut(&mut self, key: &str) -> &mut Node {
    &mut self.0[key]
  }
}

fn node_new() -> Node {
  Node::default()
}

/// Insert `path` (sequence of names) into the tree, creating nodes.
pub fn add_path(tree: &mut Node, path: &[String]) {
  let mut cur = tree;
  for node in path {
    cur = cur.entry(node.clone()).or_insert_with(node_new);
  }
}

/// Rename `key` to `new_key` (value becomes null-equivalent empty node if
/// the key was absent, mirroring `dict.pop(key, None)` into the tree —
/// in Rust the absent-key case inserts an empty node).
pub fn rename_key(tree: &mut Node, key: &str, new_key: &str) {
  match tree.shift_remove(key) {
    Some(value) => {
      tree.insert(new_key.to_string(), value);
    }
    None => {
      tree.insert(new_key.to_string(), node_new());
    }
  }
}

/// Prefix every key with its 1-based ordinal (`%02d_` by default),
/// recursively. Children always use the default format (Python quirk:
/// the recursive call drops the custom format).
pub fn set_ordinals(tree: &mut Node, ordinal_format: &str) {
  let keys: Vec<String> = tree.keys().cloned().collect();
  for (i, key) in keys.iter().enumerate() {
    let new_key = format!("{}{}", format_with_percent_d(ordinal_format, i + 1), key);
    rename_key(tree, key, &new_key);
  }
  for key in tree.keys().cloned().collect::<Vec<_>>() {
    let child = tree.get_mut(&key).unwrap();
    set_ordinals(child, "%02d_");
  }
}

fn format_with_percent_d(fmt: &str, value: usize) -> String {
  // Supports the "%02d_"-style formats: %0Nd padding then literal suffix.
  let mut out = String::new();
  let mut chars = fmt.chars().peekable();
  while let Some(c) = chars.next() {
    if c != '%' {
      out.push(c);
      continue;
    }
    let mut width: usize = 0;
    let mut padded = false;
    if chars.peek() == Some(&'0') {
      padded = true;
      chars.next();
      while let Some(d) = chars.peek().filter(|d| d.is_ascii_digit()) {
        width = width * 10 + d.to_digit(10).unwrap() as usize;
        chars.next();
      }
    }
    if chars.next() == Some('d') {
      let num = value.to_string();
      if padded && width > num.len() {
        out.push_str(&"0".repeat(width - num.len()));
      }
      out.push_str(&num);
    } else {
      out.push('%');
    }
  }
  out
}

/// Create directories for every tree path under `base_dir`.
pub fn make_dirs(tree: &Node, base_dir: &Path, dry_run: bool) -> io::Result<()> {
  for key in tree.keys() {
    let child_path = base_dir.join(key);
    if !dry_run {
      fs::create_dir_all(&child_path)?;
    } else {
      eprintln!("{}", child_path.display());
    }
    make_dirs(&tree[key], &child_path, dry_run)?;
  }
  Ok(())
}

/// Default key regularizer: Devanagari -> OPTITRANS with spaces as `_`.
pub fn default_regularizer(key: &str) -> String {
  transliteration::devanagari_to_optitrans(key, false).replace(' ', "_")
}

/// Normalize whitespace in keys and apply `regularizer` (default:
/// [`default_regularizer`]), recursively.
pub fn regularize_keys(tree: &mut Node, regularizer: &dyn Fn(&str) -> String) {
  let keys: Vec<String> = tree.keys().cloned().collect();
  for key in keys {
    let collapsed = collapse_whitespace(&key);
    let new_key = regularizer(&collapsed);
    rename_key(tree, &key, &new_key);
    if let Some(child) = tree.get_mut(&new_key) {
      regularize_keys(child, regularizer);
    }
  }
}

fn collapse_whitespace(s: &str) -> String {
  let mut out = String::new();
  let mut in_ws = false;
  for c in s.chars() {
    if c.is_whitespace() {
      if !in_ws {
        out.push(' ');
        in_ws = true;
      }
    } else {
      out.push(c);
      in_ws = false;
    }
  }
  out
}

/// Serialize a tree as indented JSON (Python `json.dumps(indent=2,
/// ensure_ascii=False)` shape — keys in insertion order).
pub fn node_to_json(tree: &Node) -> String {
  fn write_node(node: &Node, indent: usize, out: &mut String) {
    if node.is_empty() {
      out.push_str("{}");
      return;
    }
    out.push_str("{\n");
    let pad = "  ".repeat(indent + 1);
    let entries: Vec<_> = node.iter().collect();
    for (i, (key, child)) in entries.iter().enumerate() {
      out.push_str(&pad);
      out.push_str(&serde_json::to_string(key).unwrap());
      out.push_str(": ");
      write_node(child, indent + 1, out);
      if i + 1 < entries.len() {
        out.push(',');
      }
      out.push('\n');
    }
    out.push_str(&"  ".repeat(indent));
    out.push('}');
  }
  let mut out = String::new();
  write_node(tree, 0, &mut out);
  out
}

/// Build a tree from indented lines (Python `tree_from_lines`).
pub fn tree_from_lines(lines: &[String], indent_string: &str) -> Node {
  let mut root = node_new();
  let mut path: Vec<String> = vec!["root".to_string()];
  for line in lines {
    let replaced = line.replace(indent_string, "\t");
    let indent = replaced.chars().take_while(|c| *c == '\t').count() + 1;
    path.truncate(indent);
    path.push(replaced.trim().to_string());
    add_path(&mut root, &path);
  }
  root
}

/// Build a tree from a file of indented lines.
pub fn tree_from_file(file_path: &Path, indent_string: &str) -> Result<Node> {
  let text = fs::read_to_string(file_path)?;
  let lines: Vec<String> = text.lines().map(|l| format!("{l}\n")).collect();
  Ok(tree_from_lines(&lines, indent_string))
}

/// Remove empty directories under `root` (bottom-up).
pub fn remove_empty_directories(root: &Path) {
  fn visit(path: &Path) {
    if path.is_dir() {
      if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
          let p = entry.path();
          if p.is_dir() {
            visit(&p);
          }
        }
      }
      let _ = fs::remove_dir(path);
    }
  }
  visit(root);
}

// Keep Serialize import used by downstream modules re-exporting Node JSON.
#[allow(dead_code)]
fn _assert_serializable<T: Serialize>() {}
