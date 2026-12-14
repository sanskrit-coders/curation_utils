use std::path::{Path, PathBuf};

use pyo3::prelude::*;
use pyo3::types::PyDict;

use crate::conv;
use crate::json_conv::{json_to_py, py_dict_to_btree_json};

#[pyfunction]
#[pyo3(signature = (repo_base, file_path))]
pub fn ia_get_remote_name(repo_base: Option<String>, file_path: &str) -> String {
    curation_utils::archive_utility::get_remote_name(repo_base.as_deref(), file_path)
}

#[pyfunction]
pub fn ia_collect_dir_files(repo_base: &str, file_patterns: Vec<String>) -> PyResult<Vec<String>> {
    conv(curation_utils::archive_utility::collect_dir_files(
        repo_base,
        &file_patterns,
    ))
}

#[pyfunction]
pub fn ia_filter_matching_files(file_ids: Vec<String>, pattern: &str) -> PyResult<Vec<String>> {
    conv(curation_utils::archive_utility::filter_matching_files(
        &file_ids, pattern,
    ))
}

#[pyfunction]
pub fn ia_select_unaccounted(original_names: Vec<String>, local_files: Vec<String>) -> Vec<String> {
    curation_utils::archive_utility::select_unaccounted_for_files(&original_names, &local_files)
}

#[pyfunction]
#[pyo3(signature = (archive_id, config_file_path=None))]
pub fn ia_fetch_item_snapshot(
    py: Python<'_>,
    archive_id: &str,
    config_file_path: Option<String>,
) -> PyResult<Py<PyAny>> {
    let snap = conv(curation_utils::archive_utility::fetch_item_snapshot(
        archive_id,
        config_file_path.as_deref().map(Path::new),
    ))?;
    let val = serde_json::to_value(snap)
        .map_err(|e| pyo3::exceptions::PyRuntimeError::new_err(e.to_string()))?;
    json_to_py(py, &val)
}

#[pyfunction]
#[pyo3(signature = (archive_id, metadata, config_file_path=None))]
pub fn ia_modify_metadata(
    archive_id: &str,
    metadata: &Bound<'_, PyDict>,
    config_file_path: Option<String>,
) -> PyResult<()> {
    let map = py_dict_to_btree_json(metadata)?;
    conv(curation_utils::archive_utility::modify_item_metadata(
        archive_id,
        &map,
        config_file_path.as_deref().map(Path::new),
    ))
}

#[pyfunction]
#[pyo3(signature = (archive_id, files, cascade_delete=true, config_file_path=None))]
pub fn ia_delete_files(
    archive_id: &str,
    files: Vec<String>,
    cascade_delete: bool,
    config_file_path: Option<String>,
) -> PyResult<()> {
    conv(curation_utils::archive_utility::delete_remote_files(
        archive_id,
        &files,
        cascade_delete,
        config_file_path.as_deref().map(Path::new),
    ))
}

#[pyfunction]
#[pyo3(signature = (archive_id, pairs, metadata=None, config_file_path=None, queue_derive=false))]
pub fn ia_upload_files(
    archive_id: &str,
    pairs: Vec<(String, String)>,
    metadata: Option<&Bound<'_, PyDict>>,
    config_file_path: Option<String>,
    queue_derive: bool,
) -> PyResult<()> {
    let meta = match metadata {
        Some(d) => Some(py_dict_to_btree_json(d)?),
        None => None,
    };
    conv(curation_utils::archive_utility::upload_files(
        archive_id,
        &pairs,
        meta.as_ref(),
        config_file_path.as_deref().map(Path::new),
        queue_derive,
    ))
}

#[pyfunction]
#[pyo3(signature = (archive_id, remote_names, destination_dir, file_prefix="", skip_existing=true, config_file_path=None))]
pub fn ia_download_files(
    archive_id: &str,
    remote_names: Vec<String>,
    destination_dir: &str,
    file_prefix: &str,
    skip_existing: bool,
    config_file_path: Option<String>,
) -> PyResult<Vec<String>> {
    let paths: Vec<PathBuf> = conv(curation_utils::archive_utility::download_files(
        archive_id,
        &remote_names,
        Path::new(destination_dir),
        file_prefix,
        skip_existing,
        config_file_path.as_deref().map(Path::new),
    ))?;
    Ok(paths
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect())
}
