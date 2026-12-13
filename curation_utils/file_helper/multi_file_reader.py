"""Thin Python shell over the Rust `MultiFileReader` core."""

import io

from curation_utils import _core


class MultiFileReader(io.BufferedIOBase):

  def __init__(self, *args):
    filenames = []
    for arg in args:
      if isinstance(arg, str):
        filenames.append(arg)
      else:
        for name in arg:
          filenames.append(name)
    self._impl = _core.MultiFileReader(filenames)
    self.size = self._impl.size

  def __enter__(self):
    return self

  def __exit__(self, exc_type, exc_val, exc_tb):
    self.close()
    return False

  def close(self):
    self._impl = None

  def closed(self):
    return self._impl is None

  def isatty(self):
    return False

  def readable(self):
    return True

  def seek(self, offset, whence=io.SEEK_SET):
    return self._impl.seek(offset, whence)

  def seekable(self):
    return True

  def tell(self):
    return self._impl.tell()

  def writable(self):
    return False

  def read(self, n=-1):
    return self._impl.read(n)
