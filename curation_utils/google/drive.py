"""Thin Python shell over the Rust `google::drive` core (`curation_utils._core`)."""

from functools import lru_cache

from curation_utils import _core


@lru_cache(2)
def get_cached_client(google_key):
  return DriveClient(google_key=google_key)


class DriveClient(object):
  def __init__(
    self,
    google_key='/home/vvasuki/gitland/vvasuki-git/sysconf/kunchikA/google/proofing/service_account_key.json',
    folder_key='0B1_QBT-hoqqVa0xDRHFmM2EzWUk',
  ):
    self._core = _core.DriveClientCore(google_key=google_key, folder_key=folder_key)
    self.folder_key = folder_key

  def upload(self, local_file_path, mime='application/vnd.google-apps.document', max_retries=2):
    return self._core.upload(str(local_file_path), mime=mime, max_retries=max_retries)

  def download_text(self, local_file_path, file_id, mime_type="text/markdown", max_retries=5):
    self._core.download_text(str(local_file_path), str(file_id), mime_type=mime_type, max_retries=max_retries)

  def delete_file(self, file_id, max_retries=3):
    self._core.delete_file(str(file_id), max_retries=max_retries)

  def ocr_file(self, local_file_path, ocr_file_path=None):
    self._core.ocr_file(str(local_file_path), str(ocr_file_path) if ocr_file_path is not None else None)
