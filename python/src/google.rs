use std::path::Path;
use std::sync::Mutex;

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use pyo3::IntoPyObjectExt;

use crate::conv;
use crate::json_conv::{
    json_to_py, py_dict_to_btree_json, py_dict_to_json_map, py_dict_to_str_map,
};

fn block_on_once<F: std::future::Future>(fut: F) -> PyResult<F::Output> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
    Ok(rt.block_on(fut))
}

// ---------- api_helper ----------

#[pyfunction]
pub fn google_get_api_request_dict(
    py: Python<'_>,
    properties: &Bound<'_, PyDict>,
) -> PyResult<Py<PyAny>> {
    let props = py_dict_to_btree_json(properties)?;
    let built = curation_utils::google::api_helper::get_api_request_dict(&props);
    json_to_py(py, &built)
}

#[pyfunction]
#[pyo3(signature = (client_secrets_file, scopes, token_file_path=None))]
pub fn google_perform_oauth(
    client_secrets_file: &str,
    scopes: Vec<String>,
    token_file_path: Option<String>,
) -> PyResult<()> {
    let scope_refs: Vec<&str> = scopes.iter().map(String::as_str).collect();
    block_on_once(async {
        let auth = curation_utils::google::api_helper::build_authenticator(
            None,
            token_file_path.as_deref().map(Path::new),
            Some(Path::new(client_secrets_file)),
            &scope_refs,
            true,
        )
        .await
        .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
        auth.token(&scope_refs)
            .await
            .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
        Ok::<(), PyErr>(())
    })??;
    Ok(())
}

// ---------- drive ----------

#[pyclass]
pub struct DriveClientCore {
    inner: Mutex<curation_utils::google::drive::DriveClient>,
}

#[pymethods]
impl DriveClientCore {
    #[new]
    #[pyo3(signature = (google_key=None, folder_key=None))]
    fn new(google_key: Option<String>, folder_key: Option<String>) -> PyResult<Self> {
        let client = conv(curation_utils::google::drive::DriveClient::new(
            google_key.as_deref().map(Path::new),
            folder_key.as_deref(),
        ))?;
        Ok(Self {
            inner: Mutex::new(client),
        })
    }

    #[pyo3(signature = (local_file_path, mime="application/vnd.google-apps.document", max_retries=2))]
    fn upload(
        &self,
        py: Python<'_>,
        local_file_path: &str,
        mime: &str,
        max_retries: usize,
    ) -> PyResult<Py<PyAny>> {
        let guard = self.inner.lock().unwrap();
        let val = conv(guard.upload(Path::new(local_file_path), mime, max_retries))?;
        json_to_py(py, &val)
    }

    #[pyo3(signature = (local_file_path, file_id, mime_type="text/markdown", max_retries=5))]
    fn download_text(
        &self,
        local_file_path: &str,
        file_id: &str,
        mime_type: &str,
        max_retries: usize,
    ) -> PyResult<()> {
        let guard = self.inner.lock().unwrap();
        conv(guard.download_text(Path::new(local_file_path), file_id, mime_type, max_retries))
    }

    #[pyo3(signature = (file_id, max_retries=3))]
    fn delete_file(&self, file_id: &str, max_retries: usize) -> PyResult<()> {
        let guard = self.inner.lock().unwrap();
        conv(guard.delete_file(file_id, max_retries))
    }

    #[pyo3(signature = (local_file_path, ocr_file_path=None))]
    fn ocr_file(&self, local_file_path: &str, ocr_file_path: Option<String>) -> PyResult<()> {
        let guard = self.inner.lock().unwrap();
        conv(guard.ocr_file(
            Path::new(local_file_path),
            ocr_file_path.as_deref().map(Path::new),
        ))
    }
}

// ---------- sheets ----------

#[pyfunction]
pub fn sheets_get_all_values(
    spreadsheet_id: &str,
    worksheet_name: &str,
    google_key: &str,
) -> PyResult<Vec<Vec<String>>> {
    conv(curation_utils::google::sheets::get_sheet_values(
        spreadsheet_id,
        worksheet_name,
        Path::new(google_key),
    ))
}

#[pyfunction]
pub fn sheets_sanitize_filename(raw: &str) -> String {
    curation_utils::google::sheets::sanitize_sheet_filename(raw)
}

#[pyfunction]
#[pyo3(signature = (urls_and_names, destination_dir, skip_existing=true))]
pub fn sheets_download_urls(
    urls_and_names: Vec<(String, String)>,
    destination_dir: &str,
    skip_existing: bool,
) -> PyResult<Vec<String>> {
    let paths = conv(curation_utils::google::sheets::download_sheet_urls(
        &urls_and_names,
        Path::new(destination_dir),
        skip_existing,
    ))?;
    Ok(paths
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect())
}

// ---------- gmail ----------

#[pyfunction]
pub fn gmail_default_google_key() -> String {
    curation_utils::google::gmail::default_google_key()
}

#[pyfunction]
#[pyo3(signature = (google_key=None))]
pub fn gmail_default_token_file(google_key: Option<String>) -> String {
    curation_utils::google::gmail::default_token_file(google_key.as_deref())
}

#[pyfunction]
pub fn gmail_extract_header(headers: Vec<(String, String)>, name: &str) -> String {
    curation_utils::google::gmail::extract_header(&headers, name)
}

#[pyfunction]
pub fn gmail_normalize_reply_subject(subject: &str) -> String {
    curation_utils::google::gmail::normalize_reply_subject(subject)
}

#[pyfunction]
pub fn gmail_merge_references(existing_references: &str, parent_message_id: &str) -> String {
    curation_utils::google::gmail::merge_references(existing_references, parent_message_id)
}

#[pyfunction]
pub fn gmail_format_agent_attribution(llm_name: &str, prompt: &str) -> PyResult<String> {
    curation_utils::google::gmail::format_agent_attribution(llm_name, prompt)
        .map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyfunction]
pub fn gmail_prepend_agent_attribution(body: &str, llm_name: &str, prompt: &str) -> PyResult<String> {
    curation_utils::google::gmail::prepend_agent_attribution(body, llm_name, prompt)
        .map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (body, confidence="", open_question="", bold=true))]
pub fn gmail_prepend_review_header(
    body: &str,
    confidence: &str,
    open_question: &str,
    bold: bool,
) -> String {
    curation_utils::google::gmail::prepend_review_header(body, confidence, open_question, bold)
}

#[pyfunction]
#[pyo3(signature = (md_text, font_size="large"))]
pub fn gmail_markdown_to_html(md_text: &str, font_size: &str) -> String {
    curation_utils::google::gmail::markdown_to_gmail_html(md_text, font_size)
}

#[pyfunction]
pub fn gmail_is_rate_limit_error(err: &str) -> bool {
    curation_utils::google::gmail::is_rate_limit_error(err)
}

#[pyfunction]
#[pyo3(signature = (messages, domain="googlegroups.com", exclude_substrings=vec!["bvparishat".to_string()]))]
pub fn gmail_extract_group_addresses(
    messages: Vec<Bound<'_, PyDict>>,
    domain: &str,
    exclude_substrings: Vec<String>,
) -> PyResult<Vec<String>> {
    let mut vec = Vec::with_capacity(messages.len());
    for d in &messages {
        vec.push(py_dict_to_str_map(d)?);
    }
    Ok(curation_utils::google::gmail::extract_group_addresses(
        &vec,
        domain,
        &exclude_substrings,
    ))
}

#[pyfunction]
#[pyo3(signature = (messages, preferred_recipient=None))]
pub fn gmail_pick_reply_parent(
    py: Python<'_>,
    messages: Vec<Bound<'_, PyDict>>,
    preferred_recipient: Option<String>,
) -> PyResult<(Py<PyAny>, bool)> {
    let mut vec = Vec::with_capacity(messages.len());
    for d in &messages {
        vec.push(py_dict_to_str_map(d)?);
    }
    let (chosen, had_later) = curation_utils::google::gmail::pick_reply_parent(
        &vec,
        preferred_recipient.as_deref(),
    )
    .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let dict = PyDict::new(py);
    for (k, v) in chosen {
        dict.set_item(k, v)?;
    }
    Ok((dict.into_py_any(py)?, had_later))
}

#[pyfunction]
#[pyo3(signature = (to, subject=None, body="", cc=None, bcc=None, reply_to=None, html_body=None, markdown_html=false, font_size="large"))]
#[allow(clippy::too_many_arguments)]
pub fn gmail_build_message_payload(
    py: Python<'_>,
    to: &str,
    subject: Option<String>,
    body: &str,
    cc: Option<String>,
    bcc: Option<String>,
    reply_to: Option<&Bound<'_, PyDict>>,
    html_body: Option<String>,
    markdown_html: bool,
    font_size: &str,
) -> PyResult<Py<PyAny>> {
    let rt_map = match reply_to {
        Some(d) => Some(py_dict_to_str_map(d)?),
        None => None,
    };
    let built = curation_utils::google::gmail::build_message_payload(
        to,
        subject.as_deref(),
        body,
        cc.as_deref(),
        bcc.as_deref(),
        rt_map.as_ref(),
        html_body.as_deref(),
        markdown_html,
        font_size,
    )
    .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let val = serde_json::to_value(built).map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
    json_to_py(py, &val)
}

#[pyfunction]
#[pyo3(signature = (draft, recipient_mode="list-only", self_email=None, excluded_groups=vec!["bvparishat".to_string()]))]
pub fn gmail_resolve_manifest_recipients(
    draft: &Bound<'_, PyDict>,
    recipient_mode: &str,
    self_email: Option<String>,
    excluded_groups: Vec<String>,
) -> PyResult<(Vec<String>, Option<Vec<String>>)> {
    let map = py_dict_to_json_map(draft)?;
    curation_utils::google::gmail::resolve_manifest_recipients(
        &map,
        recipient_mode,
        self_email.as_deref(),
        &excluded_groups,
    )
    .map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyclass]
pub struct GmailServiceCore {
    inner: Mutex<curation_utils::google::gmail::GmailClient>,
}

#[pymethods]
impl GmailServiceCore {
    #[new]
    #[pyo3(signature = (google_key=None, token_file=None, scopes=None, interactive=true))]
    fn new(
        google_key: Option<String>,
        token_file: Option<String>,
        scopes: Option<Vec<String>>,
        interactive: bool,
    ) -> PyResult<Self> {
        let client = conv(curation_utils::google::gmail::GmailClient::connect(
            google_key.as_deref(),
            token_file.as_deref(),
            scopes.as_deref(),
            interactive,
        ))?;
        Ok(Self {
            inner: Mutex::new(client),
        })
    }

    #[pyo3(signature = (user_id="me"))]
    fn get_profile(&self, py: Python<'_>, user_id: &str) -> PyResult<Py<PyAny>> {
        let guard = self.inner.lock().unwrap();
        let val = conv(guard.get_profile(user_id))?;
        json_to_py(py, &val)
    }

    #[pyo3(signature = (query, max_results=5, user_id="me"))]
    fn list_messages(
        &self,
        py: Python<'_>,
        query: &str,
        max_results: u32,
        user_id: &str,
    ) -> PyResult<Vec<Py<PyAny>>> {
        let guard = self.inner.lock().unwrap();
        let rows = conv(guard.list_messages(query, max_results, user_id))?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let d = PyDict::new(py);
            for (k, v) in row {
                d.set_item(k, v)?;
            }
            out.push(d.into_py_any(py)?);
        }
        Ok(out)
    }

    #[pyo3(signature = (query, max_results=None, user_id="me"))]
    fn list_threads(
        &self,
        py: Python<'_>,
        query: &str,
        max_results: Option<usize>,
        user_id: &str,
    ) -> PyResult<Vec<Py<PyAny>>> {
        let guard = self.inner.lock().unwrap();
        let rows = conv(guard.list_threads(query, max_results, user_id))?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let d = PyDict::new(py);
            for (k, v) in row {
                d.set_item(k, v)?;
            }
            out.push(d.into_py_any(py)?);
        }
        Ok(out)
    }

    #[pyo3(signature = (thread_id, user_id="me"))]
    fn get_thread_messages(
        &self,
        py: Python<'_>,
        thread_id: &str,
        user_id: &str,
    ) -> PyResult<Vec<Py<PyAny>>> {
        let guard = self.inner.lock().unwrap();
        let rows = conv(guard.get_thread_messages(thread_id, user_id))?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let d = PyDict::new(py);
            for (k, v) in row {
                d.set_item(k, v)?;
            }
            out.push(d.into_py_any(py)?);
        }
        Ok(out)
    }

    #[pyo3(signature = (thread_id, user_id="me"))]
    fn get_thread_messages_full(
        &self,
        py: Python<'_>,
        thread_id: &str,
        user_id: &str,
    ) -> PyResult<Vec<Py<PyAny>>> {
        let guard = self.inner.lock().unwrap();
        let rows = conv(guard.get_thread_messages_full(thread_id, user_id))?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let d = PyDict::new(py);
            for (k, v) in row {
                d.set_item(k, v)?;
            }
            out.push(d.into_py_any(py)?);
        }
        Ok(out)
    }

    #[pyo3(signature = (msg_id, format="minimal", user_id="me"))]
    fn get_message(
        &self,
        py: Python<'_>,
        msg_id: &str,
        format: &str,
        user_id: &str,
    ) -> PyResult<Py<PyAny>> {
        let guard = self.inner.lock().unwrap();
        let val = conv(guard.get_message(msg_id, format, user_id))?;
        json_to_py(py, &val)
    }

    #[pyo3(signature = (msg_id, attachment_id, user_id="me"))]
    fn get_attachment(
        &self,
        py: Python<'_>,
        msg_id: &str,
        attachment_id: &str,
        user_id: &str,
    ) -> PyResult<Py<PyAny>> {
        let guard = self.inner.lock().unwrap();
        let data = conv(guard.get_attachment(msg_id, attachment_id, user_id))?;
        Ok(pyo3::types::PyBytes::new(py, &data).into_any().unbind())
    }

    #[pyo3(signature = (raw_b64url, thread_id=None, user_id="me", label_ids=None))]
    fn send_raw(
        &self,
        py: Python<'_>,
        raw_b64url: &str,
        thread_id: Option<String>,
        user_id: &str,
        label_ids: Option<Vec<String>>,
    ) -> PyResult<Py<PyAny>> {
        let guard = self.inner.lock().unwrap();
        let val = conv(guard.send_raw(
            raw_b64url,
            thread_id.as_deref(),
            user_id,
            label_ids.as_deref(),
        ))?;
        json_to_py(py, &val)
    }

    #[pyo3(signature = (raw_b64url, thread_id=None, user_id="me", label_ids=None, max_retries=5, base_backoff_secs=20.0))]
    fn send_raw_with_retry(
        &self,
        py: Python<'_>,
        raw_b64url: &str,
        thread_id: Option<String>,
        user_id: &str,
        label_ids: Option<Vec<String>>,
        max_retries: usize,
        base_backoff_secs: f64,
    ) -> PyResult<Py<PyAny>> {
        let guard = self.inner.lock().unwrap();
        let val = conv(guard.send_raw_with_retry(
            raw_b64url,
            thread_id.as_deref(),
            user_id,
            label_ids.as_deref(),
            max_retries,
            base_backoff_secs,
        ))?;
        json_to_py(py, &val)
    }

    #[pyo3(signature = (scopes=None))]
    fn ensure_scopes(&self, scopes: Option<Vec<String>>) -> PyResult<()> {
        let guard = self.inner.lock().unwrap();
        let refs: Vec<&str> = match scopes.as_ref() {
            Some(v) => v.iter().map(String::as_str).collect(),
            None => Vec::new(),
        };
        conv(guard.ensure_scopes(&refs))
    }

    #[pyo3(signature = (msg_id, add_label_ids=None, remove_label_ids=None, user_id="me"))]
    fn modify_message(
        &self,
        py: Python<'_>,
        msg_id: &str,
        add_label_ids: Option<Vec<String>>,
        remove_label_ids: Option<Vec<String>>,
        user_id: &str,
    ) -> PyResult<Py<PyAny>> {
        let guard = self.inner.lock().unwrap();
        let val = conv(guard.modify_message(
            msg_id,
            &add_label_ids.unwrap_or_default(),
            &remove_label_ids.unwrap_or_default(),
            user_id,
        ))?;
        json_to_py(py, &val)
    }

    #[pyo3(signature = (msg_ids, add_label_ids=None, remove_label_ids=None, user_id="me"))]
    fn batch_modify_messages(
        &self,
        msg_ids: Vec<String>,
        add_label_ids: Option<Vec<String>>,
        remove_label_ids: Option<Vec<String>>,
        user_id: &str,
    ) -> PyResult<usize> {
        let guard = self.inner.lock().unwrap();
        conv(guard.batch_modify_messages(
            &msg_ids,
            &add_label_ids.unwrap_or_default(),
            &remove_label_ids.unwrap_or_default(),
            user_id,
        ))
    }

    #[pyo3(signature = (limit=50, dry_run=false, user_id="me"))]
    fn clear_fixed_ci_emails(
        &self,
        py: Python<'_>,
        limit: u32,
        dry_run: bool,
        user_id: &str,
    ) -> PyResult<Py<PyAny>> {
        let guard = self.inner.lock().unwrap();
        let val = conv(curation_utils::google::gmail::clear_fixed_ci_emails(
            &guard, limit, dry_run, user_id,
        ))?;
        json_to_py(py, &val)
    }
}
