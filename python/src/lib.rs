//! PyO3 bindings for the `curation_utils` core crate.
//!
//! The Python package is a mere shell over this module
//! (`curation_utils._core`); all real logic lives in the Rust crates.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use pyo3::create_exception;
use pyo3::exceptions::{PyIOError, PyRuntimeError};
use pyo3::prelude::*;
use pyo3::IntoPyObjectExt;
use pyo3::types::{PyDict, PyList};

use curation_utils::file_helper::FileHelperError;

mod archive;
mod google;
mod json_conv;
mod scraping;
mod social;

create_exception!(_core, CurationUtilsError, PyRuntimeError, "curation_utils core error");
create_exception!(_core, FatalCleanError, CurationUtilsError, "unrecoverable bad-char cleanup failure");

fn to_pyerr(err: FileHelperError) -> PyErr {
  match err {
    FileHelperError::Io(e) => PyIOError::new_err(e.to_string()),
    FileHelperError::Fatal(msg) => FatalCleanError::new_err(msg),
    other => CurationUtilsError::new_err(other.to_string()),
  }
}

type PyResult<T> = Result<T, PyErr>;

pub(crate) fn conv<T>(r: Result<T, FileHelperError>) -> PyResult<T> {
  r.map_err(to_pyerr)
}

// ---------- file_helper ----------

#[pyfunction]
fn clear_bad_chars(s: &str) -> String {
  curation_utils::file_helper::clear_bad_chars(s)
}

#[pyfunction]
fn detect_encoding(file_path: &str) -> PyResult<Option<String>> {
  conv(curation_utils::file_helper::detect_encoding(Path::new(file_path)))
}

#[pyfunction]
fn unicodify(file_path: &str) -> PyResult<()> {
  conv(curation_utils::file_helper::unicodify(Path::new(file_path)))
}

#[pyfunction]
#[pyo3(signature = (file_path, dry_run=false))]
fn clear_bad_chars_in_file(file_path: &str, dry_run: bool) -> PyResult<()> {
  conv(curation_utils::file_helper::clear_bad_chars_in_file(Path::new(file_path), dry_run))
}

#[pyfunction]
#[pyo3(signature = (input_path_list, output_path, add_newline_inbetween=false))]
fn concatenate_files(
  input_path_list: Vec<String>,
  output_path: String,
  add_newline_inbetween: bool,
) -> PyResult<()> {
  let inputs: Vec<PathBuf> = input_path_list.iter().map(PathBuf::from).collect();
  conv(curation_utils::file_helper::concatenate_files(&inputs, Path::new(&output_path), add_newline_inbetween))
}

#[pyfunction]
fn clean_file_path(file_path: &str) -> String {
  curation_utils::file_helper::clean_file_path(file_path)
}

#[pyfunction]
fn clean_file_name(name: &str) -> String {
  curation_utils::file_helper::clean_file_name(name)
}

#[pyfunction]
#[pyo3(signature = (dir_path, dry_run=false))]
fn clean_file_names(dir_path: &str, dry_run: bool) -> PyResult<()> {
  conv(curation_utils::file_helper::clean_file_names(Path::new(dir_path), dry_run))
}

#[pyfunction]
#[pyo3(signature = (source_dir, dest_dir, file_pattern, file_name_filter=None))]
fn copy_file_tree(
  py: Python<'_>,
  source_dir: &str,
  dest_dir: &str,
  file_pattern: &str,
  file_name_filter: Option<Py<PyAny>>,
) -> PyResult<()> {
  match file_name_filter {
    None => conv(curation_utils::file_helper::copy_file_tree(source_dir, dest_dir, file_pattern, None)),
    Some(filter) => {
      let mut f = |path: &Path| -> bool {
        Python::attach(|py| {
          filter
            .call1(py, (path.to_string_lossy().into_owned(),))
            .map(|_| true)
            .unwrap_or(false)
        })
      };
      let _ = py;
      conv(curation_utils::file_helper::copy_file_tree(source_dir, dest_dir, file_pattern, Some(&mut f)))
    }
  }
}

#[pyfunction]
#[pyo3(signature = (url, filepath=None))]
fn download_file(url: &str, filepath: Option<String>) -> PyResult<String> {
  conv(curation_utils::file_helper::download_file(url, filepath.as_deref()))
}

#[pyfunction]
fn remove_empty_dirs(path: &str) -> PyResult<()> {
  conv(curation_utils::file_helper::remove_empty_dirs(Path::new(path)))
}

#[pyfunction]
#[pyo3(signature = (text, source_script=None, max_length=50, maybe_use_dravidian_variant="yes", mixed_languages_in_titles=true))]
fn get_storage_name(
  text: &str,
  source_script: Option<String>,
  max_length: Option<usize>,
  maybe_use_dravidian_variant: &str,
  mixed_languages_in_titles: bool,
) -> PyResult<String> {
  conv(curation_utils::file_helper::get_storage_name(
    text,
    source_script.as_deref(),
    max_length,
    maybe_use_dravidian_variant,
    mixed_languages_in_titles,
  ))
}

#[pyfunction]
#[pyo3(signature = (file_path, source_script, max_length=50, mixed_languages_in_titles=true, maybe_use_dravidian_variant="no"))]
fn get_storage_path(
  file_path: &str,
  source_script: &str,
  max_length: Option<usize>,
  mixed_languages_in_titles: bool,
  maybe_use_dravidian_variant: &str,
) -> PyResult<String> {
  conv(curation_utils::file_helper::get_storage_path(
    file_path,
    source_script,
    max_length,
    mixed_languages_in_titles,
    maybe_use_dravidian_variant,
  ))
}

#[pyfunction]
#[pyo3(signature = (dir_path, source_script=None, dry_run=false, max_length=20))]
fn rename_files_with_storage_name(dir_path: &str, source_script: Option<String>, dry_run: bool, max_length: usize) -> PyResult<()> {
  conv(curation_utils::file_helper::rename_files_with_storage_name(
    Path::new(dir_path),
    source_script.as_deref(),
    dry_run,
    max_length,
  ))
}

#[pyfunction]
#[pyo3(signature = (paths_in, latest_file_paths, dry_run=false))]
fn substitute_with_latest(paths_in: Vec<String>, latest_file_paths: Vec<String>, dry_run: bool) -> PyResult<()> {
  let paths: Vec<PathBuf> = paths_in.iter().map(PathBuf::from).collect();
  let latest: Vec<PathBuf> = latest_file_paths.iter().map(PathBuf::from).collect();
  conv(curation_utils::file_helper::substitute_with_latest(&paths, &latest, dry_run))
}

#[pyfunction]
#[pyo3(signature = (name_map, path_prefix=None, dry_run=false))]
fn rename_files(name_map: &Bound<'_, PyDict>, path_prefix: Option<String>, dry_run: bool) -> PyResult<()> {
  let mut pairs = Vec::new();
  for (k, v) in name_map.iter() {
    pairs.push((k.extract::<String>()?, v.extract::<String>()?));
  }
  conv(curation_utils::file_helper::rename_files(&pairs, path_prefix.as_deref(), dry_run))
}

#[pyfunction]
#[pyo3(signature = (src_dir, dest_dir, pattern="**/*.md"))]
fn find_files_with_same_basename(
  py: Python<'_>,
  src_dir: &str,
  dest_dir: &str,
  pattern: &str,
) -> PyResult<(Py<PyAny>, Vec<String>)> {
  let (matching, unmatched) = conv(curation_utils::file_helper::find_files_with_same_basename(
    Path::new(src_dir),
    Path::new(dest_dir),
    pattern,
  ))?;
  let list = PyList::empty(py);
  for (src, dests) in &matching {
    let dest_strs: Vec<String> = dests.iter().map(|d| d.to_string_lossy().into_owned()).collect();
    list.append((src.to_string_lossy().into_owned(), dest_strs))?;
  }
  Ok((list.into_py_any(py).expect("into_py_any"), unmatched))
}

#[pyfunction]
fn find_file_with_prefix(path_prefix: &str) -> Option<String> {
  curation_utils::file_helper::find_file_with_prefix(path_prefix)
}

#[pyfunction]
fn list_dirtree(py: Python<'_>, rootdir: &str) -> PyResult<Py<PyAny>> {
  let entries = curation_utils::file_helper::list_dirtree(Path::new(rootdir));
  let list = PyList::empty(py);
  for e in &entries {
    let d = PyDict::new(py);
    d.set_item("title", &e.title)?;
    if e.folder.is_some() {
      d.set_item("path", &e.path)?;
      d.set_item("folder", true)?;
      d.set_item("lazy", true)?;
    }
    d.set_item("key", &e.key)?;
    list.append(d)?;
  }
  Ok(list.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
fn deduce_format_from_filename(filename: &str) -> Option<String> {
  curation_utils::file_helper::deduce_format_from_filename(filename).map(|s| s.to_string())
}

#[pyfunction]
fn move_file_cross_device_safe(src: &str, dst: &str) -> PyResult<()> {
  conv(curation_utils::file_helper::move_file_cross_device_safe(src, dst))
}

// ---------- transliteration helpers (for shells) ----------

#[pyfunction]
fn detect(text: &str) -> &'static str {
  curation_utils::transliteration::detect(text)
}

#[pyfunction]
fn mark_off_non_indic_in_line(text: &str, scheme_name: &str) -> String {
  curation_utils::transliteration::mark_off_non_indic_in_line(text, scheme_name)
}

#[pyfunction]
#[pyo3(signature = (text, source_script, maybe_use_dravidian_variant="yes", suspend_on_angle=false))]
fn transliterate_to_optitrans(
  text: &str,
  source_script: &str,
  maybe_use_dravidian_variant: &str,
  suspend_on_angle: bool,
) -> PyResult<String> {
  conv(curation_utils::transliteration::transliterate_to_optitrans(
    text,
    source_script,
    maybe_use_dravidian_variant,
    suspend_on_angle,
  ).map_err(FileHelperError::from))
}

// ---------- dir_helper (dict <-> Node conversion) ----------

fn dict_to_node(dict: &Bound<'_, PyDict>) -> PyResult<curation_utils::dir_helper::Node> {
  let mut node = curation_utils::dir_helper::Node::default();
  for (k, v) in dict.iter() {
    let key: String = k.extract()?;
    let child_dict: Bound<'_, PyDict> = v.extract()?;
    node.insert(key, dict_to_node(&child_dict)?);
  }
  Ok(node)
}

fn refill_dict(py: Python<'_>, dict: &Bound<'_, PyDict>, node: &curation_utils::dir_helper::Node) -> PyResult<()> {
  dict.clear();
  for (k, v) in node.iter() {
    let child = PyDict::new(py);
    refill_dict(py, &child, v)?;
    dict.set_item(k, child)?;
  }
  Ok(())
}

#[pyfunction]
fn node_add_path(py: Python<'_>, dict: &Bound<'_, PyDict>, path: Vec<String>) -> PyResult<()> {
  let mut node = dict_to_node(dict)?;
  curation_utils::dir_helper::add_path(&mut node, &path);
  refill_dict(py, dict, &node)
}

#[pyfunction]
fn node_rename_key(py: Python<'_>, dict: &Bound<'_, PyDict>, key: &str, new_key: &str) -> PyResult<()> {
  let mut node = dict_to_node(dict)?;
  curation_utils::dir_helper::rename_key(&mut node, key, new_key);
  refill_dict(py, dict, &node)
}

#[pyfunction]
#[pyo3(signature = (dict, ordinal_format="%02d_"))]
fn node_set_ordinals(py: Python<'_>, dict: &Bound<'_, PyDict>, ordinal_format: &str) -> PyResult<()> {
  let mut node = dict_to_node(dict)?;
  curation_utils::dir_helper::set_ordinals(&mut node, ordinal_format);
  refill_dict(py, dict, &node)
}

#[pyfunction]
#[pyo3(signature = (dict, base_dir, dry_run=false))]
fn node_make_dirs(dict: &Bound<'_, PyDict>, base_dir: &str, dry_run: bool) -> PyResult<()> {
  let node = dict_to_node(dict)?;
  curation_utils::dir_helper::make_dirs(&node, Path::new(base_dir), dry_run)
    .map_err(|e| PyIOError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (dict, regularizer=None))]
fn node_regularize_keys(py: Python<'_>, dict: &Bound<'_, PyDict>, regularizer: Option<Py<PyAny>>) -> PyResult<()> {
  let mut node = dict_to_node(dict)?;
  match regularizer {
    None => {
      curation_utils::dir_helper::regularize_keys(&mut node, &curation_utils::dir_helper::default_regularizer)
    }
    Some(f) => {
      let regularizer_fn = |key: &str| -> String {
        Python::attach(|py| {
          f.call1(py, (key,))
            .and_then(|o| o.extract::<String>(py))
            .unwrap_or_else(|_| key.to_string())
        })
      };
      curation_utils::dir_helper::regularize_keys(&mut node, &regularizer_fn);
    }
  }
  refill_dict(py, dict, &node)
}

#[pyfunction]
fn node_to_json(dict: &Bound<'_, PyDict>) -> PyResult<String> {
  let node = dict_to_node(dict)?;
  Ok(curation_utils::dir_helper::node_to_json(&node))
}

#[pyfunction]
#[pyo3(signature = (lines, indent_string="  "))]
fn tree_from_lines(py: Python<'_>, lines: Vec<String>, indent_string: &str) -> PyResult<Py<PyAny>> {
  let node = curation_utils::dir_helper::tree_from_lines(&lines, indent_string);
  let dict = PyDict::new(py);
  refill_dict(py, &dict, &node)?;
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
#[pyo3(signature = (file_path, indent_string="  "))]
fn tree_from_file(py: Python<'_>, file_path: &str, indent_string: &str) -> PyResult<Py<PyAny>> {
  let node = conv(curation_utils::dir_helper::tree_from_file(Path::new(file_path), indent_string))?;
  let dict = PyDict::new(py);
  refill_dict(py, &dict, &node)?;
  Ok(dict.into_py_any(py).expect("into_py_any"))
}

#[pyfunction]
fn remove_empty_directories(root: &str) {
  curation_utils::dir_helper::remove_empty_directories(Path::new(root));
}

// ---------- list_helper ----------

#[pyfunction]
fn split_into_n_bits(_py: Python<'_>, list_in: &Bound<'_, PyList>, n: usize) -> Vec<Vec<Py<PyAny>>> {
  let indices: Vec<usize> = (0..list_in.len()).collect();
  curation_utils::list_helper::split_into_n_bits(&indices, n)
    .into_iter()
    .map(|chunk| chunk.into_iter().map(|i| list_in.get_item(i).unwrap().unbind()).collect())
    .collect()
}

#[pyfunction]
fn divide_chunks(py: Python<'_>, list_in: &Bound<'_, PyList>, n: usize) -> Vec<Vec<Py<PyAny>>> {
  let _ = py;
  let indices: Vec<usize> = (0..list_in.len()).collect();
  curation_utils::list_helper::divide_chunks(&indices, n)
    .into_iter()
    .map(|chunk| chunk.into_iter().map(|i| list_in.get_item(i).unwrap().unbind()).collect())
    .collect()
}

// ---------- creds ----------

fn toml_to_py(py: Python<'_>, value: &toml::Value) -> PyResult<Py<PyAny>> {
  use toml::Value as V;
  Ok(match value {
    V::String(s) => s.into_py_any(py).expect("into_py_any"),
    V::Integer(i) => i.into_py_any(py).expect("into_py_any"),
    V::Float(f) => f.into_py_any(py).expect("into_py_any"),
    V::Boolean(b) => b.into_py_any(py).expect("into_py_any"),
    V::Datetime(dt) => dt.to_string().into_py_any(py).expect("into_py_any"),
    V::Array(arr) => {
      let list = PyList::empty(py);
      for item in arr {
        list.append(toml_to_py(py, item)?)?;
      }
      list.into_py_any(py).expect("into_py_any")
    }
    V::Table(table) => {
      let dict = PyDict::new(py);
      for (k, v) in table {
        dict.set_item(k, toml_to_py(py, v)?)?;
      }
      dict.into_py_any(py).expect("into_py_any")
    }
  })
}

#[pyfunction]
#[pyo3(signature = (key, path="/home/vvasuki/gitland/vvasuki-git/sysconf/kunchikA/tokens.toml", default=None))]
fn get_toml_value(py: Python<'_>, key: &str, path: &str, default: Option<Py<PyAny>>) -> PyResult<Py<PyAny>> {
  match conv(curation_utils::creds::get_toml_value(key, Path::new(path), None))? {
    Some(v) => toml_to_py(py, &v),
    None => Ok(default.map(|d| d).unwrap_or_else(|| py.None())),
  }
}

// ---------- multi_file_reader ----------

#[pyclass]
struct MultiFileReader {
  inner: Mutex<curation_utils::multi_file_reader::MultiFileReader>,
}

#[pymethods]
impl MultiFileReader {
  #[new]
  fn new(paths: Vec<String>) -> PyResult<Self> {
    let pathbufs: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let inner = curation_utils::multi_file_reader::MultiFileReader::new(&pathbufs)
      .map_err(|e| PyIOError::new_err(e.to_string()))?;
    Ok(Self { inner: Mutex::new(inner) })
  }

  fn read(&self, py: Python<'_>, n: isize) -> PyResult<Py<PyAny>> {
    let mut guard = self.inner.lock().unwrap();
    if n < 0 {
      let mut buf = Vec::new();
      guard.read_to_end(&mut buf).map_err(|e| PyIOError::new_err(e.to_string()))?;
      Ok(pyobject_bytes(py, &buf))
    } else {
      let mut buf = vec![0u8; n as usize];
      let read = guard.read(&mut buf).map_err(|e| PyIOError::new_err(e.to_string()))?;
      buf.truncate(read);
      Ok(pyobject_bytes(py, &buf))
    }
  }

  fn seek(&self, offset: i64, whence: i32) -> PyResult<u64> {
    let pos = match whence {
      0 => SeekFrom::Start(offset as u64),
      1 => SeekFrom::Current(offset),
      2 => SeekFrom::End(offset),
      _ => SeekFrom::Start(offset as u64),
    };
    self
      .inner
      .lock()
      .unwrap()
      .seek(pos)
      .map_err(|e| PyIOError::new_err(e.to_string()))
  }

  fn tell(&self) -> PyResult<u64> {
    self
      .inner
      .lock()
      .unwrap()
      .seek(SeekFrom::Current(0))
      .map_err(|e| PyIOError::new_err(e.to_string()))
  }

  #[getter]
  fn size(&self) -> u64 {
    self.inner.lock().unwrap().size()
  }

  fn readable(&self) -> bool {
    true
  }

  fn seekable(&self) -> bool {
    true
  }

  fn writable(&self) -> bool {
    false
  }

  fn isatty(&self) -> bool {
    false
  }
}

fn pyobject_bytes(py: Python<'_>, bytes: &[u8]) -> Py<PyAny> {
  use pyo3::types::PyBytes;
  PyBytes::new(py, bytes).into_py_any(py).expect("into_py_any")
}

#[pymodule]
fn _core(m: &Bound<'_, PyModule>) -> PyResult<()> {
  m.add_function(wrap_pyfunction!(clear_bad_chars, m)?)?;
  m.add_function(wrap_pyfunction!(detect_encoding, m)?)?;
  m.add_function(wrap_pyfunction!(unicodify, m)?)?;
  m.add_function(wrap_pyfunction!(clear_bad_chars_in_file, m)?)?;
  m.add_function(wrap_pyfunction!(concatenate_files, m)?)?;
  m.add_function(wrap_pyfunction!(clean_file_path, m)?)?;
  m.add_function(wrap_pyfunction!(clean_file_name, m)?)?;
  m.add_function(wrap_pyfunction!(clean_file_names, m)?)?;
  m.add_function(wrap_pyfunction!(copy_file_tree, m)?)?;
  m.add_function(wrap_pyfunction!(download_file, m)?)?;
  m.add_function(wrap_pyfunction!(remove_empty_dirs, m)?)?;
  m.add_function(wrap_pyfunction!(get_storage_name, m)?)?;
  m.add_function(wrap_pyfunction!(get_storage_path, m)?)?;
  m.add_function(wrap_pyfunction!(rename_files_with_storage_name, m)?)?;
  m.add_function(wrap_pyfunction!(substitute_with_latest, m)?)?;
  m.add_function(wrap_pyfunction!(rename_files, m)?)?;
  m.add_function(wrap_pyfunction!(find_files_with_same_basename, m)?)?;
  m.add_function(wrap_pyfunction!(find_file_with_prefix, m)?)?;
  m.add_function(wrap_pyfunction!(list_dirtree, m)?)?;
  m.add_function(wrap_pyfunction!(deduce_format_from_filename, m)?)?;
  m.add_function(wrap_pyfunction!(move_file_cross_device_safe, m)?)?;
  m.add_function(wrap_pyfunction!(detect, m)?)?;
  m.add_function(wrap_pyfunction!(mark_off_non_indic_in_line, m)?)?;
  m.add_function(wrap_pyfunction!(transliterate_to_optitrans, m)?)?;
  m.add_function(wrap_pyfunction!(node_add_path, m)?)?;
  m.add_function(wrap_pyfunction!(node_rename_key, m)?)?;
  m.add_function(wrap_pyfunction!(node_set_ordinals, m)?)?;
  m.add_function(wrap_pyfunction!(node_make_dirs, m)?)?;
  m.add_function(wrap_pyfunction!(node_regularize_keys, m)?)?;
  m.add_function(wrap_pyfunction!(node_to_json, m)?)?;
  m.add_function(wrap_pyfunction!(tree_from_lines, m)?)?;
  m.add_function(wrap_pyfunction!(tree_from_file, m)?)?;
  m.add_function(wrap_pyfunction!(remove_empty_directories, m)?)?;
  m.add_function(wrap_pyfunction!(split_into_n_bits, m)?)?;
  m.add_function(wrap_pyfunction!(divide_chunks, m)?)?;
  m.add_function(wrap_pyfunction!(get_toml_value, m)?)?;
  m.add_class::<MultiFileReader>()?;

  // archive_utility
  m.add_function(wrap_pyfunction!(archive::ia_get_remote_name, m)?)?;
  m.add_function(wrap_pyfunction!(archive::ia_collect_dir_files, m)?)?;
  m.add_function(wrap_pyfunction!(archive::ia_filter_matching_files, m)?)?;
  m.add_function(wrap_pyfunction!(archive::ia_select_unaccounted, m)?)?;
  m.add_function(wrap_pyfunction!(archive::ia_fetch_item_snapshot, m)?)?;
  m.add_function(wrap_pyfunction!(archive::ia_modify_metadata, m)?)?;
  m.add_function(wrap_pyfunction!(archive::ia_delete_files, m)?)?;
  m.add_function(wrap_pyfunction!(archive::ia_upload_files, m)?)?;
  m.add_function(wrap_pyfunction!(archive::ia_download_files, m)?)?;

  // google
  m.add_function(wrap_pyfunction!(google::google_get_api_request_dict, m)?)?;
  m.add_function(wrap_pyfunction!(google::google_perform_oauth, m)?)?;
  m.add_class::<google::DriveClientCore>()?;
  m.add_function(wrap_pyfunction!(google::sheets_get_all_values, m)?)?;
  m.add_function(wrap_pyfunction!(google::sheets_sanitize_filename, m)?)?;
  m.add_function(wrap_pyfunction!(google::sheets_download_urls, m)?)?;
  m.add_function(wrap_pyfunction!(google::gmail_default_google_key, m)?)?;
  m.add_function(wrap_pyfunction!(google::gmail_default_token_file, m)?)?;
  m.add_function(wrap_pyfunction!(google::gmail_extract_header, m)?)?;
  m.add_function(wrap_pyfunction!(google::gmail_normalize_reply_subject, m)?)?;
  m.add_function(wrap_pyfunction!(google::gmail_merge_references, m)?)?;
  m.add_function(wrap_pyfunction!(google::gmail_format_agent_attribution, m)?)?;
  m.add_function(wrap_pyfunction!(google::gmail_prepend_agent_attribution, m)?)?;
  m.add_function(wrap_pyfunction!(google::gmail_prepend_review_header, m)?)?;
  m.add_function(wrap_pyfunction!(google::gmail_markdown_to_html, m)?)?;
  m.add_function(wrap_pyfunction!(google::gmail_is_rate_limit_error, m)?)?;
  m.add_function(wrap_pyfunction!(google::gmail_extract_group_addresses, m)?)?;
  m.add_function(wrap_pyfunction!(google::gmail_pick_reply_parent, m)?)?;
  m.add_function(wrap_pyfunction!(google::gmail_build_message_payload, m)?)?;
  m.add_function(wrap_pyfunction!(google::gmail_resolve_manifest_recipients, m)?)?;
  m.add_class::<google::GmailServiceCore>()?;

  // social
  m.add_function(wrap_pyfunction!(social::social_default_tokens_toml, m)?)?;
  m.add_function(wrap_pyfunction!(social::social_default_token_file, m)?)?;
  m.add_function(wrap_pyfunction!(social::social_load_toml_section, m)?)?;
  m.add_function(wrap_pyfunction!(social::social_load_json_cache, m)?)?;
  m.add_function(wrap_pyfunction!(social::social_save_json_cache, m)?)?;
  m.add_function(wrap_pyfunction!(social::social_generate_pkce_pair, m)?)?;
  m.add_function(wrap_pyfunction!(social::social_build_authorize_url, m)?)?;
  m.add_function(wrap_pyfunction!(social::social_extract_code_from_input, m)?)?;
  m.add_function(wrap_pyfunction!(social::social_run_localhost_oauth_callback, m)?)?;
  m.add_function(wrap_pyfunction!(social::social_read_text_with_attribution, m)?)?;
  m.add_function(wrap_pyfunction!(social::linkedin_default_token_file, m)?)?;
  m.add_function(wrap_pyfunction!(social::linkedin_resolve_app_credentials, m)?)?;
  m.add_function(wrap_pyfunction!(social::linkedin_fetch_userinfo, m)?)?;
  m.add_function(wrap_pyfunction!(social::linkedin_exchange_code, m)?)?;
  m.add_function(wrap_pyfunction!(social::linkedin_authorize_interactively, m)?)?;
  m.add_function(wrap_pyfunction!(social::linkedin_load_access_token, m)?)?;
  m.add_function(wrap_pyfunction!(social::linkedin_build_post_request, m)?)?;
  m.add_function(wrap_pyfunction!(social::linkedin_publish_post, m)?)?;
  m.add_function(wrap_pyfunction!(social::x_default_token_file, m)?)?;
  m.add_function(wrap_pyfunction!(social::x_authorize_pkce, m)?)?;
  m.add_function(wrap_pyfunction!(social::x_refresh_pkce_token, m)?)?;
  m.add_function(wrap_pyfunction!(social::x_resolve_session_summary, m)?)?;
  m.add_function(wrap_pyfunction!(social::x_build_post_payload, m)?)?;
  m.add_function(wrap_pyfunction!(social::x_whoami, m)?)?;
  m.add_function(wrap_pyfunction!(social::x_publish_post, m)?)?;
  m.add_function(wrap_pyfunction!(social::ig_default_token_file, m)?)?;
  m.add_function(wrap_pyfunction!(social::ig_fetch_me, m)?)?;
  m.add_function(wrap_pyfunction!(social::ig_authorize_with_code, m)?)?;
  m.add_function(wrap_pyfunction!(social::ig_authorize_interactively, m)?)?;
  m.add_function(wrap_pyfunction!(social::ig_load_access_token, m)?)?;
  m.add_function(wrap_pyfunction!(social::ig_validate_media_params, m)?)?;
  m.add_function(wrap_pyfunction!(social::ig_publish_photo, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_default_session_file, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_resolve_credentials, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_load_sync_state, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_save_sync_state, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_update_sync_state_from_records, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_sanitize_filename, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_is_pdf_document, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_matches_extension_filter, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_plan_download_path, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_select_dialog_match, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_format_size, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_auth, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_whoami, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_list_dialogs, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_audit_user_dms, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_fetch_messages, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_download_documents, m)?)?;
  m.add_function(wrap_pyfunction!(social::tg_send_message, m)?)?;

  // scraping
  m.add_function(wrap_pyfunction!(scraping::scrape_sleep_approx, m)?)?;
  m.add_function(wrap_pyfunction!(scraping::scrape_find_chrome_binary, m)?)?;
  m.add_function(wrap_pyfunction!(scraping::scrape_get_base_url, m)?)?;
  m.add_function(wrap_pyfunction!(scraping::scrape_clean_url, m)?)?;
  m.add_function(wrap_pyfunction!(scraping::scrape_get_url, m)?)?;
  m.add_function(wrap_pyfunction!(scraping::scrape_get_html, m)?)?;
  m.add_function(wrap_pyfunction!(scraping::scrape_get_post_html, m)?)?;
  m.add_function(wrap_pyfunction!(scraping::scrape_select_texts, m)?)?;
  m.add_function(wrap_pyfunction!(scraping::scrape_select_attrs, m)?)?;
  m.add_class::<scraping::BrowserSessionCore>()?;

  m.add("CurationUtilsError", m.py().get_type::<CurationUtilsError>())?;
  m.add("FatalCleanError", m.py().get_type::<FatalCleanError>())?;
  Ok(())
}
