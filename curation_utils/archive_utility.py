import logging, regex
import os
import pprint
from pathlib import Path

for handler in logging.root.handlers[:]:
  logging.root.removeHandler(handler)
logging.basicConfig(
  level=logging.DEBUG,
  format="%(levelname)s:%(asctime)s:%(module)s:%(lineno)d %(message)s"
)


class ArchiveItem(object):
  """
  Represents an archive.org item.
  """

  def __init__(self, archive_id, metadata=None, config_file_path="/home/vvasuki/.config/internetarchive/ia.ini", repo_base=None):
    """
    
    :param archive_id: 
    :param config_file_path:
    :param repo_base: In archive item, place each file in a folder mirroring its local location.
    """
    import internetarchive
    self.repo_base = repo_base
    self.archive_id = archive_id
    self.archive_session = internetarchive.get_session(config_file=config_file_path)
    self.archive_item = internetarchive.get_item(archive_id, config_file=config_file_path)
    self.metadata = metadata
    logging.info(self.archive_item.identifier)

    self.original_item_files = list(filter(
      lambda x: x["source"] == "original" and not x["name"].startswith(self.archive_item.identifier) and not x[
        "name"].startswith("_"), self.archive_item.files))
    self.original_item_file_names = sorted(map(lambda x: x["name"], self.original_item_files))

  def __str__(self, *args, **kwargs):
    return self.archive_id

  def update_metadata(self, metadata):
    self.metadata = metadata
    if not self.archive_item.exists:
      logging.error("Archive item ought to exist for this to work, but it does not.")
    else:
      self.archive_item.modify_metadata(metadata=self.metadata)

  def get_remote_name(self, file_path):
    """
    
    :param file_path: A path like git_repo_name/mp3/xyz.mp3
    :return: If self.repo_base : git_repo_name/xyz.mp3, else: xyz.mp3
    """
    basename = os.path.basename(file_path)
    import regex
    return regex.sub(self.repo_base + "/*", "", file_path) if self.repo_base else basename


  def delete_matching(self, pattern, dry_run=False):
    files_to_delete = []
    file_ids = list(self.item_files_dict.keys()) if hasattr(self, "item_files_dict") else self.original_item_file_names
    for file_id in file_ids:
      if regex.fullmatch(pattern, file_id) is not None:
        files_to_delete.append(file_id)
    
    logging.info(f"Deleting {files_to_delete}")
    if not dry_run:
      import internetarchive
      internetarchive.delete(self.archive_item.identifier, files=files_to_delete, cascade_delete=True, access_key=self.archive_session.access_key, secret_key=self.archive_session.secret_key)

  def delete_unaccounted_for_files(self, all_files_or_dir, dry_run=False):
    """
    Delete all unaccounted-for-files among all_files.

    May not satisfactorily delete files under directories.
    :param all_files_or_dir: This has to include exactly _every_ file that is expected to be present in the archive item.
    """
    if all_files_or_dir is None:
      all_files_or_dir = self.repo_base
    if isinstance(all_files_or_dir, str):
      local_basenames = list(map(os.path.basename, os.listdir(all_files_or_dir)))
    else:
      local_basenames = list(map(os.path.basename, all_files_or_dir))
    # Deletion
    false_original_item_file_names = list(
      filter(lambda x: x not in local_basenames, self.original_item_file_names))
    if len(false_original_item_file_names) > 0:
      logging.info("************************* Deleting %s the below unaccounted for files: \n%s", self, pprint.pformat(
        false_original_item_file_names))
    if len(false_original_item_file_names) > 0 and not dry_run:
      import internetarchive
      internetarchive.delete(self.archive_item.identifier, files=false_original_item_file_names, cascade_delete=True,
                             access_key=self.archive_session.access_key, secret_key=self.archive_session.secret_key)

  def update_with_files(self, file_paths, overwrite_all=False, dry_run=False):
    """
    Upload some files.

    :param file_paths: List of Strings.
    :param overwrite_all: Boolean.
    :param dry_run: Boolean.
    """
    if len(file_paths) == 0:
      logging.debug("file_paths is empty.")
      import traceback
      # for line in traceback.format_stack():
      #     logging.debug(line.strip())
      return
    logging.info("************************* Now uploading to %s from %s", self, os.path.dirname(file_paths[0]))
    remote_names = list(map(lambda file_path: self.get_remote_name(file_path), file_paths))
    remote_name_to_file_path = dict(
      zip(remote_names, file_paths))
    logging.info(f"Got {len(self.original_item_file_names)} remote files and {len(remote_names)} local files.")
    remote_name_to_file_path_filtered = remote_name_to_file_path
    if not overwrite_all:
      remote_name_to_file_path_filtered = dict(
        filter(lambda item: item[0] not in self.original_item_file_names, remote_name_to_file_path.items()))
    logging.info(f"Uploading {len(remote_name_to_file_path_filtered)} files")
    # logging.debug(pprint.pformat(remote_name_to_file_path_filtered.items()))
    if dry_run:
      logging.warning("Not doing anything - in dry_run mode")
    else:
      if len(remote_name_to_file_path_filtered) > 0:
        # checksum=True seems to not avoid frequent reuploads. Archive item mp3 checksum end up varying because of metadata changes? 
        responses = self.archive_item.upload(remote_name_to_file_path_filtered, verbose=False, checksum=False,
                                             verify=False, metadata=self.metadata, retries=6, queue_derive=False)
        logging.info(pprint.pformat(dict(zip(remote_name_to_file_path_filtered.keys(), responses))))
        # It is futile to do the below as archive.org says that the file does not exist for newly uploaded files.
        # for basename in remote_name_to_file_path_filtered.keys():
        #     self.update_mp3_metadata(mp3_file=basename_to_file[basename])
      else:
        logging.warning("Found nothing to update!")

  def update_from_dir(self, file_patterns=["*"], dry_run=False, overwrite_all=False):
    # Alternate glob file patterns - **/* for recursion.
    file_paths = []
    for file_pattern in file_patterns:
      file_paths.extend(str(p) for p in Path(self.repo_base).glob(file_pattern) if p.is_file())
    file_paths = sorted(set(file_paths))
    self.update_with_files(file_paths=file_paths, overwrite_all=overwrite_all, dry_run=dry_run)

  def download_original_files(self, destination_dir, file_prefix="", skip_existing=True):
    import wget
    os.makedirs(destination_dir, exist_ok=True)
    urls = [os.path.join(self.archive_item.urls.download, x) for x in self.original_item_file_names]
    for url in urls:
      extension = os.path.splitext(url)[1]
      remote_file_name = os.path.basename(url)
      out_file = os.path.join(destination_dir, "%s%s" % (file_prefix, remote_file_name))
      if not skip_existing or not os.path.exists(out_file):
        logging.info("Getting %s as %s", url, out_file)
        wget.download(url=url, out=out_file)
      else:
        logging.info("Skipping existing file %s", out_file)


def update_item(item_id, dir_path, file_patterns=["*.mp3", "*.txt", "*.pdf"], metadata=None):
  logging.info(f"To {item_id} from {dir_path}")
  archive_item = ArchiveItem(archive_id=item_id,
                                        repo_base=dir_path, metadata=metadata)
  archive_item.update_from_dir(file_patterns=file_patterns)
