"""Thin Python shell over the Rust `list_helper` core."""

from collections import OrderedDict

from curation_utils import _core


def split_into_n_bits(list_in, n):
  yield from _core.split_into_n_bits(list_in, n)


def divide_chunks(list_in, n):
  yield from _core.divide_chunks(list_in, n)


class OrderedDefaultDict(OrderedDict):  # name according to default
  def __init__(self, default_fn):
    self.default_fn = default_fn

  def __missing__(self, key):
    self[key] = value = self.default_fn()
    return value
