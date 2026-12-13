"""Thin Python shell over the Rust `dir_helper` core.

`Node` keeps its historical dict-subclass behaviour (attribute access,
auto-vivification on missing keys); all tree logic lives in Rust.
"""

from curation_utils import _core


class Node(dict):

  def __getattr__(self, attr):
    return self[attr]

  def __setattr__(self, attr, val):
    self[attr] = val

  def __missing__(self, key):
    value = self[key] = type(self)()  # retain local pointer to value
    return value  # faster to return than dict lookup

  def add_path(self, path):
    _core.node_add_path(self, list(path))

  def rename_key(self, key, new_key):
    _core.node_rename_key(self, key, new_key)

  def set_ordinals(self, ordinal_format="%02d_"):
    _core.node_set_ordinals(self, ordinal_format)

  def make_dirs(self, base_dir, dry_run=False):
    _core.node_make_dirs(self, base_dir, dry_run=dry_run)

  def regularize_keys(self, regularizer=None):
    _core.node_regularize_keys(self, regularizer)

  def __str__(self):
    return _core.node_to_json(self)


def _node_from_dict(d):
  node = Node()
  for k, v in d.items():
    node[k] = _node_from_dict(v)
  return node


def tree_from_lines(lines, indent_string="  "):
  return _node_from_dict(_core.tree_from_lines(list(lines), indent_string))


def tree_from_file(file_path, indent_string="  "):
  return _node_from_dict(_core.tree_from_file(file_path, indent_string))


def remove_empty_directories(root):
  _core.remove_empty_directories(root)
