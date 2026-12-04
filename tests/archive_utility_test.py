from curation_utils.archive_utility import ArchiveItem


def _make_stub_item(repo_base, original_files=()):
  item = ArchiveItem.__new__(ArchiveItem)
  item.repo_base = str(repo_base)
  item.archive_id = "test_item"
  item.original_item_file_names = list(original_files)
  return item


def test_update_from_dir_combines_all_patterns(tmp_path):
  (tmp_path / "a.mp3").write_bytes(b"mp3")
  (tmp_path / "notes.txt").write_text("txt")
  (tmp_path / "doc.pdf").write_bytes(b"pdf")
  (tmp_path / "ignored.wav").write_bytes(b"wav")
  (tmp_path / "subdir.mp3").mkdir()

  captured = {}
  item = _make_stub_item(tmp_path)
  item.update_with_files = lambda file_paths, overwrite_all=False, dry_run=False: captured.update(
      file_paths=file_paths, overwrite_all=overwrite_all, dry_run=dry_run
  )

  item.update_from_dir(file_patterns=["*.mp3", "*.txt", "*.pdf"], dry_run=True)

  assert captured["dry_run"] is True
  assert captured["file_paths"] == sorted([
      str(tmp_path / "a.mp3"),
      str(tmp_path / "notes.txt"),
      str(tmp_path / "doc.pdf"),
  ])


def test_delete_matching_falls_back_to_original_item_file_names(tmp_path):
  item = _make_stub_item(tmp_path, original_files=["a.mp3", "b.txt", "c.mp3"])
  # Dry run should succeed on base ArchiveItem without item_files_dict.
  item.delete_matching(pattern=r".*\.mp3", dry_run=True)
