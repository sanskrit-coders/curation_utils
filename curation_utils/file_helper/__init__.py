"""Thin Python shell over the Rust core (`curation_utils._core`).

All logic lives in the `curation_utils` Rust crate; this module only
re-exports it with the historical Python signatures (plus the two
compatibility shims noted inline).
"""

import sys as _sys
from pathlib import Path as _Path

from curation_utils import _core

clear_bad_chars = _core.clear_bad_chars
detect_encoding = _core.detect_encoding
unicodify = _core.unicodify
concatenate_files = _core.concatenate_files
clean_file_path = _core.clean_file_path
clean_file_name = _core.clean_file_name
clean_file_names = _core.clean_file_names
download_file = _core.download_file
remove_empty_dirs = _core.remove_empty_dirs
get_storage_name = _core.get_storage_name
get_storage_path = _core.get_storage_path
rename_files_with_storage_name = _core.rename_files_with_storage_name
substitute_with_latest = _core.substitute_with_latest
rename_files = _core.rename_files
find_file_with_prefix = _core.find_file_with_prefix
list_dirtree = _core.list_dirtree
deduce_format_from_filename = _core.deduce_format_from_filename
move_file_cross_device_safe = _core.move_file_cross_device_safe


def clear_bad_chars_in_file(file_path, dry_run=False):
  try:
    _core.clear_bad_chars_in_file(file_path, dry_run=dry_run)
  except _core.FatalCleanError:
    # The Python original logs fatal and exits here.
    _sys.exit(1)


def copy_file_tree(source_dir, dest_dir, file_pattern, file_name_filter=None):
  if file_name_filter is None:
    return _core.copy_file_tree(source_dir, dest_dir, file_pattern)
  # The Python original calls the filter with pathlib.Path objects.
  return _core.copy_file_tree(source_dir, dest_dir, file_pattern,
                               lambda p: file_name_filter(_Path(p)))


def find_files_with_same_basename(src_dir, dest_dir, pattern="**/*.md"):
  matching_list, unmatched = _core.find_files_with_same_basename(str(src_dir), str(dest_dir), pattern)
  # The Python original keys the match dict by pathlib.Path.
  matching = {_Path(src): dests for src, dests in matching_list}
  return (matching, unmatched)
