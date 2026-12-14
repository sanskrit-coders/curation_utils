"""Thin Python shell over the Rust `google::sheets` core (`curation_utils._core`)."""

from curation_utils import _core


def get_sheet_values(spreadhsheet_id, worksheet_name, google_key):
  return _core.sheets_get_all_values(spreadhsheet_id, worksheet_name, str(google_key))


class IndexSheet(object):
  def __init__(self, spreadhsheet_id, worksheet_name, google_key, id_column):
    import pandas
    values = get_sheet_values(spreadhsheet_id, worksheet_name, google_key)
    headers = values[0] if values else []
    rows = values[1:] if len(values) > 1 else []
    df = pandas.DataFrame(rows, columns=headers)
    self.id_column = id_column
    if id_column in df.columns:
      df = df.set_index(id_column)
    self._df = df

  def get_df(self):
    return self._df

  def get_value(self, id, column_name):
    try:
      return self._df.loc[id, column_name]
    except KeyError:
      return None


class FileUrlSheet(IndexSheet):
  """Represents image/file URL data stored in a Google spreadsheet."""

  def __init__(self, spreadhsheet_id, worksheet_name, google_key, url_column, file_name_column=None):
    super(FileUrlSheet, self).__init__(
      spreadhsheet_id=spreadhsheet_id,
      worksheet_name=worksheet_name,
      google_key=google_key,
      id_column=url_column,
    )
    self.file_name_column = file_name_column

  def get_file_name(self, url):
    return _core.sheets_sanitize_filename(str(self._df.loc[url, self.file_name_column]))

  def download_all(self, destination_dir, skip_existing=True):
    pairs = [(str(url), self.get_file_name(url=url)) for url in self._df.index]
    return _core.sheets_download_urls(pairs, str(destination_dir), skip_existing=skip_existing)
