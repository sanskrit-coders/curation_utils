"""Thin Python shell over the Rust `archive_utility` core (`curation_utils._core`)."""

import logging
import os

from curation_utils import _core


class _ArchiveItemProxy:
  def __init__(self, snapshot):
    self.identifier = snapshot["archive_id"]
    self.exists = snapshot["exists"]
    self.files = snapshot["files"]
    self.urls = type("_Urls", (), {"download": snapshot["download_base_url"]})()


class ArchiveItem(object):
  """Represents an archive.org item (backed by Rust `internetarchive-rs`)."""

  def __init__(self, archive_id, metadata=None, config_file_path="/home/vvasuki/.config/internetarchive/ia.ini", repo_base=None):
    self.repo_base = repo_base
    self.archive_id = archive_id
    self._config_file_path = config_file_path
    self.metadata = metadata
    snapshot = _core.ia_fetch_item_snapshot(archive_id, config_file_path)
    self.archive_item = _ArchiveItemProxy(snapshot)
    self.original_item_files = snapshot["original_item_files"]
    self.original_item_file_names = snapshot["original_item_file_names"]
    logging.info(self.archive_id)

  def __str__(self, *args, **kwargs):
    return self.archive_id

  def update_metadata(self, metadata):
    self.metadata = metadata
    if not self.archive_item.exists:
      logging.error("Archive item ought to exist for this to work, but it does not.")
    else:
      _core.ia_modify_metadata(self.archive_id, dict(self.metadata), getattr(self, "_config_file_path", None))

  def get_remote_name(self, file_path):
    return _core.ia_get_remote_name(self.repo_base, str(file_path))

  def delete_matching(self, pattern, dry_run=False):
    file_ids = list(self.item_files_dict.keys()) if hasattr(self, "item_files_dict") else self.original_item_file_names
    files_to_delete = _core.ia_filter_matching_files(list(file_ids), pattern)
    logging.info(f"Deleting {files_to_delete}")
    if not dry_run and files_to_delete:
      _core.ia_delete_files(self.archive_id, files_to_delete, True, getattr(self, "_config_file_path", None))

  def delete_unaccounted_for_files(self, all_files_or_dir, dry_run=False):
    if all_files_or_dir is None:
      all_files_or_dir = self.repo_base
    if isinstance(all_files_or_dir, str):
      local_files = [os.path.join(all_files_or_dir, f) for f in os.listdir(all_files_or_dir)]
    else:
      local_files = [str(p) for p in all_files_or_dir]
    unaccounted = _core.ia_select_unaccounted(list(self.original_item_file_names), local_files)
    if unaccounted:
      logging.info("Deleting %s unaccounted files: %s", self, unaccounted)
    if unaccounted and not dry_run:
      _core.ia_delete_files(self.archive_id, unaccounted, True, getattr(self, "_config_file_path", None))

  def update_with_files(self, file_paths, overwrite_all=False, dry_run=False):
    if not file_paths:
      return
    pairs = []
    for fp in file_paths:
      rname = self.get_remote_name(fp)
      if overwrite_all or rname not in self.original_item_file_names:
        pairs.append((rname, str(fp)))
    logging.info("Uploading %d files to %s", len(pairs), self)
    if dry_run:
      logging.warning("Not doing anything - in dry_run mode")
    elif pairs:
      _core.ia_upload_files(
        self.archive_id,
        pairs,
        dict(self.metadata) if self.metadata else None,
        getattr(self, "_config_file_path", None),
        False,
      )

  def update_from_dir(self, file_patterns=("*",), dry_run=False, overwrite_all=False):
    file_paths = _core.ia_collect_dir_files(str(self.repo_base), list(file_patterns))
    self.update_with_files(file_paths=file_paths, overwrite_all=overwrite_all, dry_run=dry_run)

  def download_original_files(self, destination_dir, file_prefix="", skip_existing=True):
    _core.ia_download_files(
      self.archive_id,
      list(self.original_item_file_names),
      str(destination_dir),
      file_prefix,
      skip_existing,
      getattr(self, "_config_file_path", None),
    )


def update_item(item_id, dir_path, file_patterns=("*.mp3", "*.txt", "*.pdf"), metadata=None):
  logging.info(f"To {item_id} from {dir_path}")
  archive_item = ArchiveItem(archive_id=item_id, repo_base=dir_path, metadata=metadata)
  archive_item.update_from_dir(file_patterns=file_patterns)
