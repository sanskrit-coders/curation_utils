"""Golden tests promoted from the Rust-port differential harness (diff_cu/diff_storage).

Expected values were verified byte-identical against the pre-port Python
implementations during migration; they now pin the Rust-backed behavior.
"""

import os

import pytest

from curation_utils import creds, dir_helper, file_helper, list_helper
from curation_utils.file_helper.multi_file_reader import MultiFileReader

pytest.importorskip("curation_utils._core")


def test_tree_from_lines():
  lines = ["a\n", "  b\n", "  c\n", "    d\n", "e\n", "  f g\n"]
  t = dir_helper.tree_from_lines(lines)
  assert str(t) == '{\n  "root": {\n    "a": {\n      "b": {},\n      "c": {\n        "d": {}\n      }\n    },\n    "e": {\n      "f g": {}\n    }\n  }\n}'
  t.set_ordinals()
  assert str(t) == '{\n  "01_root": {\n    "01_a": {\n      "01_b": {},\n      "02_c": {\n        "01_d": {}\n      }\n    },\n    "02_e": {\n      "01_f g": {}\n    }\n  }\n}'


def test_tree_regularize_and_autovivify():
  t = dir_helper.tree_from_lines(["विद्या\n", "  धर्मः\n"])
  t.regularize_keys()
  assert str(t) == '{\n  "root": {\n    "vidyA": {\n      "dharmaH": {}\n    }\n  }\n}'
  node = dir_helper.Node()
  node["x"]["y"] = node["x"]["z"]
  assert str(node) == '{\n  "x": {\n    "z": {},\n    "y": {}\n  }\n}'


def test_list_helper():
  assert list(list_helper.split_into_n_bits(list(range(10)), 3)) == [[0, 1, 2, 3], [4, 5, 6], [7, 8, 9]]
  assert list(list_helper.divide_chunks(list(range(10)), 3)) == [[0, 1, 2], [3, 4, 5], [6, 7, 8], [9]]
  d = list_helper.OrderedDefaultDict(list)
  d["a"].append(1)
  assert list(d.items()) == [("a", [1])]


def test_creds_get_toml_value(tmp_path):
  p = tmp_path / "c.toml"
  p.write_text('a = 1\n[sec]\nb = "x"\n[sec.sub]\nc = [1,2]\n', encoding="utf-8")
  assert creds.get_toml_value("a", str(p)) == 1
  assert creds.get_toml_value("sec.b", str(p)) == "x"
  assert creds.get_toml_value("sec.sub.c", str(p)) == [1, 2]
  assert creds.get_toml_value("sec.missing", str(p)) is None
  assert creds.get_toml_value("missing.deep", str(p)) is None
  assert creds.get_toml_value("nope", str(p), default="D") == "D"


def test_multi_file_reader(tmp_path):
  p1 = tmp_path / "a.bin"; p2 = tmp_path / "b.bin"
  p1.write_bytes(b"hello"); p2.write_bytes(b"WORLD!")
  r = MultiFileReader(str(p1), [str(p2)])
  assert r.read(3) == b"hel"
  assert r.read(4) == b"loWO"
  assert r.tell() == 7
  r.seek(2)
  assert r.read(100) == b"lloWORLD!"
  r.seek(0)
  assert r.read() == b"helloWORLD!"
  assert r.size == 11


def test_file_helper_fs_ops(tmp_path):
  (tmp_path / "x.md").write_text("one", encoding="utf-8")
  (tmp_path / "y.md").write_text("two", encoding="utf-8")
  file_helper.concatenate_files([str(tmp_path / "x.md"), str(tmp_path / "y.md")], str(tmp_path / "out.txt"), add_newline_inbetween=True)
  assert (tmp_path / "out.txt").read_text(encoding="utf-8") == "one\ntwo\n"
  p = tmp_path / "real.md"
  p.write_text("a\u00a0b\u200bc", encoding="utf-8")
  file_helper.clear_bad_chars_in_file(str(p))
  assert p.read_text(encoding="utf-8") == "abc"
  d = tmp_path / "ren"; d.mkdir()
  (d / "विद्या.md").write_text("x", encoding="utf-8")
  (d / "विद्या 2.md").write_text("y", encoding="utf-8")
  # max_length=200 avoids the default 20-char segment truncation mangling
  # pytest's long tmp_path parent segments (faithful to the original API).
  file_helper.rename_files_with_storage_name(str(d), source_script="devanagari", dry_run=False, max_length=200)
  assert sorted(os.listdir(d)) == ["vidyA.md", "vidyA_2.md"]
  assert file_helper.get_storage_path("a/विद्या.md", source_script="devanagari") == "a/vidyA.md"


STORAGE_NAME_GOLDEN = {('saṁskṛtam', 'iast', 'plain'): 'samskRtam', ('saṁskṛtam', 'iast', 'short'): 'samskRtam', ('saṁskṛtam', 'iast', 'nodrav'): 'samskRtam', ('saṁskṛtam', 'iast', 'mono'): 'samskRtam', ('saṃskṛtam', 'iast', 'plain'): 'saMskRtam', ('saṃskṛtam', 'iast', 'short'): 'saMskRtam', ('saṃskṛtam', 'iast', 'nodrav'): 'saMskRtam', ('saṃskṛtam', 'iast', 'mono'): 'saMskRtam', ('saMskRtam', 'hk', 'plain'): 'saMskRtam', ('saMskRtam', 'hk', 'short'): 'saMskRtam', ('saMskRtam', 'hk', 'nodrav'): 'saMskRtam', ('saMskRtam', 'hk', 'mono'): 'saMskRtam', ('Hello World saṁskṛtam', 'iast', 'plain'): 'Hello_World_samskRtam', ('Hello World saṁskṛtam', 'iast', 'short'): 'Hello_Worl', ('Hello World saṁskṛtam', 'iast', 'nodrav'): 'Hello_World_samskRtam', ('Hello World saṁskṛtam', 'iast', 'mono'): 'hello_World_samskRtam', ('Vishnu', 'iast', 'plain'): 'Vishnu', ('Vishnu', 'iast', 'short'): 'Vishnu', ('Vishnu', 'iast', 'nodrav'): 'Vishnu', ('Vishnu', 'iast', 'mono'): 'vishnu', ('vidyā', 'iast', 'plain'): 'vidyA', ('vidyā', 'iast', 'short'): 'vidyA', ('vidyā', 'iast', 'nodrav'): 'vidyA', ('vidyā', 'iast', 'mono'): 'vidyA', ('kṛṣṇa', 'iast', 'plain'): 'kRShNa', ('kṛṣṇa', 'iast', 'short'): 'kRShNa', ('kṛṣṇa', 'iast', 'nodrav'): 'kRShNa', ('kṛṣṇa', 'iast', 'mono'): 'kRShNa', ('śrī', 'iast', 'plain'): 'shrI', ('śrī', 'iast', 'short'): 'shrI', ('śrī', 'iast', 'nodrav'): 'shrI', ('śrī', 'iast', 'mono'): 'shrI', ('dharmasya', 'hk', 'plain'): 'dharmasya', ('dharmasya', 'hk', 'short'): 'dharmasya', ('dharmasya', 'hk', 'nodrav'): 'dharmasya', ('dharmasya', 'hk', 'mono'): 'dharmasya', ('rāmāyaṇa', 'iso', 'plain'): 'rAmAyaNa', ('rāmāyaṇa', 'iso', 'short'): 'rAmAyaNa', ('rāmāyaṇa', 'iso', 'nodrav'): 'rAmAyaNa', ('rāmāyaṇa', 'iso', 'mono'): 'rAmAyaNa', ('Mahābhārata', 'iast', 'plain'): 'mahAbhArata', ('Mahābhārata', 'iast', 'short'): 'mahAbhArat', ('Mahābhārata', 'iast', 'nodrav'): 'mahAbhArata', ('Mahābhārata', 'iast', 'mono'): 'mahAbhArata', ('dharmaśāstra', 'iast', 'plain'): 'dharmashAstra', ('dharmaśāstra', 'iast', 'short'): 'dharmashAs', ('dharmaśāstra', 'iast', 'nodrav'): 'dharmashAstra', ('dharmaśāstra', 'iast', 'mono'): 'dharmashAstra', ('aṃśa', 'iast', 'plain'): 'aMsha', ('aṃśa', 'iast', 'short'): 'aMsha', ('aṃśa', 'iast', 'nodrav'): 'aMsha', ('aṃśa', 'iast', 'mono'): 'aMsha', ('विद्या', 'devanagari', 'plain'): 'vidyA', ('विद्या', 'devanagari', 'short'): 'vidyA', ('विद्या', 'devanagari', 'nodrav'): 'vidyA', ('विद्या', 'devanagari', 'mono'): 'vidyA', ('संस्कृतम्', 'devanagari', 'plain'): 'saMskRtam', ('संस्कृतम्', 'devanagari', 'short'): 'saMskRtam', ('संस्कृतम्', 'devanagari', 'nodrav'): 'saMskRtam', ('संस्कृतम्', 'devanagari', 'mono'): 'saMskRtam', ('कृष्ण', 'devanagari', 'plain'): 'kRShNa', ('कृष्ण', 'devanagari', 'short'): 'kRShNa', ('कृष्ण', 'devanagari', 'nodrav'): 'kRShNa', ('कृष्ण', 'devanagari', 'mono'): 'kRShNa', ('श्रीराम', 'devanagari', 'plain'): 'shrIrAma', ('श्रीराम', 'devanagari', 'short'): 'shrIrAma', ('श्रीराम', 'devanagari', 'nodrav'): 'shrIrAma', ('श्रीराम', 'devanagari', 'mono'): 'shrIrAma', ('धर्मशास्त्र', 'devanagari', 'plain'): 'dharmashAstra', ('धर्मशास्त्र', 'devanagari', 'short'): 'dharmashAs', ('धर्मशास्त्र', 'devanagari', 'nodrav'): 'dharmashAstra', ('धर्मशास्त्र', 'devanagari', 'mono'): 'dharmashAstra', ('१३–१४', 'devanagari', 'plain'): '13-14', ('१३–१४', 'devanagari', 'short'): '13-14', ('१३–१४', 'devanagari', 'nodrav'): '13-14', ('१३–१४', 'devanagari', 'mono'): '13-14', ('VERZEICHNISS DER VERS- UND CAPITELANFÄNGE DES KÂṬHAKAM', 'devanagari', 'plain'): 'VERZEICHNISS_DER_VERS-_UND_CAPITELANFANGE_DES_KATH', ('VERZEICHNISS DER VERS- UND CAPITELANFÄNGE DES KÂṬHAKAM', 'devanagari', 'short'): 'VERZEICHNI', ('VERZEICHNISS DER VERS- UND CAPITELANFÄNGE DES KÂṬHAKAM', 'devanagari', 'nodrav'): 'VERZEICHNISS_DER_VERS-_UND_CAPITELANFANGE_DES_KATH', ('VERZEICHNISS DER VERS- UND CAPITELANFÄNGE DES KÂṬHAKAM', 'devanagari', 'mono'): 'VERZEICHNISS_DER_VERS-_UND_CAPITELANFANGE_DES_KATH', ('https://example.com/a.b', 'iast', 'plain'): 'https__example_com__a_b', ('https://example.com/a.b', 'iast', 'short'): 'https__exa', ('https://example.com/a.b', 'iast', 'nodrav'): 'https__example_com__a_b', ('https://example.com/a.b', 'iast', 'mono'): 'https__example_chom__a_b', ('a/b c.d', 'devanagari', 'plain'): 'a__b_c_d', ('a/b c.d', 'devanagari', 'short'): 'a__b_c_d', ('a/b c.d', 'devanagari', 'nodrav'): 'a__b_c_d', ('a/b c.d', 'devanagari', 'mono'): 'a__b_c_d', ('क्षत्रिय', 'devanagari', 'plain'): 'xatriya', ('क्षत्रिय', 'devanagari', 'short'): 'xatriya', ('क्षत्रिय', 'devanagari', 'nodrav'): 'xatriya', ('क्षत्रिय', 'devanagari', 'mono'): 'xatriya', ('ज्ञानी', 'devanagari', 'plain'): 'jnAnI', ('ज्ञानी', 'devanagari', 'short'): 'jnAnI', ('ज्ञानी', 'devanagari', 'nodrav'): 'jnAnI', ('ज्ञानी', 'devanagari', 'mono'): 'jnAnI', ('dīkṣā', 'iast', 'plain'): 'dIxA', ('dīkṣā', 'iast', 'short'): 'dIxA', ('dīkṣā', 'iast', 'nodrav'): 'dIxA', ('dīkṣā', 'iast', 'mono'): 'dIxA', ('yajña', 'iast', 'plain'): 'yajna', ('yajña', 'iast', 'short'): 'yajna', ('yajña', 'iast', 'nodrav'): 'yajna', ('yajña', 'iast', 'mono'): 'yajna', ('aṣṭādhyāyī', 'iast', 'plain'): 'aShTAdhyAyI', ('aṣṭādhyāyī', 'iast', 'short'): 'aShTAdhyAy', ('aṣṭādhyāyī', 'iast', 'nodrav'): 'aShTAdhyAyI', ('aṣṭādhyāyī', 'iast', 'mono'): 'aShTAdhyAyI', ('Itihāsa', 'iast', 'plain'): 'itihAsa', ('Itihāsa', 'iast', 'short'): 'itihAsa', ('Itihāsa', 'iast', 'nodrav'): 'itihAsa', ('Itihāsa', 'iast', 'mono'): 'itihAsa', ('purāṇa', 'iast', 'plain'): 'purANa', ('purāṇa', 'iast', 'short'): 'purANa', ('purāṇa', 'iast', 'nodrav'): 'purANa', ('purāṇa', 'iast', 'mono'): 'purANa', ('ṁ', 'iast', 'plain'): 'm', ('ṁ', 'iast', 'short'): 'm', ('ṁ', 'iast', 'nodrav'): 'm', ('ṁ', 'iast', 'mono'): 'm', ('ṃ', 'iast', 'plain'): 'M', ('ṃ', 'iast', 'short'): 'M', ('ṃ', 'iast', 'nodrav'): 'M', ('ṃ', 'iast', 'mono'): 'M', ('kiṃ', 'iast', 'plain'): 'kiM', ('kiṃ', 'iast', 'short'): 'kiM', ('kiṃ', 'iast', 'nodrav'): 'kiM', ('kiṃ', 'iast', 'mono'): 'kiM', ('saṁskṛta', 'iso', 'plain'): 'saMsk.Dta', ('saṁskṛta', 'iso', 'short'): 'saMsk.Dta', ('saṁskṛta', 'iso', 'nodrav'): 'saMsk.Dta', ('saṁskṛta', 'iso', 'mono'): 'saMsk.Dta', ('tāntra', 'iast', 'plain'): 'tAntra', ('tāntra', 'iast', 'short'): 'tAntra', ('tāntra', 'iast', 'nodrav'): 'tAntra', ('tāntra', 'iast', 'mono'): 'tAntra'}


@pytest.mark.parametrize("key,expected", sorted(STORAGE_NAME_GOLDEN.items()))
def test_get_storage_name_golden(key, expected):
  text, scheme, label = key
  kwargs = {"plain": {}, "short": {"max_length": 10}, "nodrav": {"maybe_use_dravidian_variant": "no"}, "mono": {"mixed_languages_in_titles": False}}[label]
  assert file_helper.get_storage_name(text, source_script=scheme, **kwargs) == expected
