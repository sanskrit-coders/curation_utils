use std::path::Path;

use pyo3::exceptions::{PyRuntimeError, PyTimeoutError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use pyo3::IntoPyObjectExt;

use crate::conv;
use crate::json_conv::{json_map_to_py_dict, json_to_py, py_dict_to_json_map};

// ---------- _oauth ----------

#[pyfunction]
pub fn social_default_tokens_toml() -> String {
    curation_utils::social::oauth::default_tokens_toml()
}

#[pyfunction]
#[pyo3(signature = (filename, social_dir=None))]
pub fn social_default_token_file(filename: &str, social_dir: Option<String>) -> String {
    curation_utils::social::oauth::default_social_token_file(filename, social_dir.as_deref())
}

#[pyfunction]
#[pyo3(signature = (section, tokens_toml=None))]
pub fn social_load_toml_section(
    py: Python<'_>,
    section: &str,
    tokens_toml: Option<String>,
) -> PyResult<Py<PyAny>> {
    let map = curation_utils::social::oauth::load_toml_section(section, tokens_toml.as_deref());
    Ok(json_map_to_py_dict(py, &map)?.into_py_any(py)?)
}

#[pyfunction]
pub fn social_load_json_cache(py: Python<'_>, token_file: &str) -> PyResult<Py<PyAny>> {
    match conv(curation_utils::social::oauth::load_json_cache(token_file))? {
        Some(map) => Ok(json_map_to_py_dict(py, &map)?.into_py_any(py)?),
        None => Ok(py.None()),
    }
}

#[pyfunction]
pub fn social_save_json_cache(token_file: &str, payload: &Bound<'_, PyDict>) -> PyResult<String> {
    let map = py_dict_to_json_map(payload)?;
    conv(curation_utils::social::oauth::save_json_cache(
        token_file, &map,
    ))
}

#[pyfunction]
pub fn social_generate_pkce_pair() -> (String, String) {
    curation_utils::social::oauth::generate_pkce_pair()
}

#[pyfunction]
pub fn social_build_authorize_url(
    auth_endpoint: &str,
    params: Vec<(String, String)>,
) -> String {
    curation_utils::social::oauth::build_authorize_url(auth_endpoint, &params)
}

#[pyfunction]
#[pyo3(signature = (code_or_url, expected_state=None))]
pub fn social_extract_code_from_input(
    code_or_url: &str,
    expected_state: Option<String>,
) -> PyResult<String> {
    curation_utils::social::oauth::extract_code_from_input(code_or_url, expected_state.as_deref())
        .map_err(|e| {
            let msg = e.to_string();
            if msg.contains("Missing OAuth") || msg.contains("No `code`") {
                PyValueError::new_err(msg)
            } else {
                PyRuntimeError::new_err(msg)
            }
        })
}

#[pyfunction]
#[pyo3(signature = (authorize_url, redirect_uri, expected_state, timeout_seconds=180, open_browser=true))]
pub fn social_run_localhost_oauth_callback(
    py: Python<'_>,
    authorize_url: &str,
    redirect_uri: &str,
    expected_state: &str,
    timeout_seconds: u64,
    open_browser: bool,
) -> PyResult<String> {
    let url_s = authorize_url.to_string();
    let redir_s = redirect_uri.to_string();
    let state_s = expected_state.to_string();
    py.detach(|| {
        curation_utils::social::oauth::run_localhost_oauth_callback(
            &url_s,
            &redir_s,
            &state_s,
            timeout_seconds,
            open_browser,
        )
    })
    .map_err(|e| {
        let msg = e.to_string();
        if msg.contains("Timed out") {
            PyTimeoutError::new_err(msg)
        } else {
            PyRuntimeError::new_err(msg)
        }
    })
}

#[pyfunction]
#[pyo3(signature = (body_file, llm_name=None, prompt=None))]
pub fn social_read_text_with_attribution(
    body_file: &str,
    llm_name: Option<String>,
    prompt: Option<String>,
) -> PyResult<String> {
    conv(curation_utils::social::oauth::read_text_with_attribution(
        body_file,
        llm_name.as_deref(),
        prompt.as_deref(),
    ))
}

// ---------- linkedin ----------

#[pyfunction]
pub fn linkedin_default_token_file() -> String {
    curation_utils::social::linkedin::default_token_file()
}

#[pyfunction]
#[pyo3(signature = (client_id=None, client_secret=None, redirect_uri=None, tokens_toml=None))]
pub fn linkedin_resolve_app_credentials(
    client_id: Option<String>,
    client_secret: Option<String>,
    redirect_uri: Option<String>,
    tokens_toml: Option<String>,
) -> PyResult<(String, String, String)> {
    conv(curation_utils::social::linkedin::resolve_app_credentials(
        client_id.as_deref(),
        client_secret.as_deref(),
        redirect_uri.as_deref(),
        tokens_toml.as_deref(),
    ))
}

#[pyfunction]
pub fn linkedin_fetch_userinfo(py: Python<'_>, access_token: &str) -> PyResult<Py<PyAny>> {
    let map = conv(curation_utils::social::linkedin::fetch_userinfo(access_token))?;
    Ok(json_map_to_py_dict(py, &map)?.into_py_any(py)?)
}

#[pyfunction]
#[pyo3(signature = (code_or_url, client_id=None, client_secret=None, redirect_uri=None, scopes=None, token_file=None, tokens_toml=None))]
pub fn linkedin_exchange_code(
    py: Python<'_>,
    code_or_url: &str,
    client_id: Option<String>,
    client_secret: Option<String>,
    redirect_uri: Option<String>,
    scopes: Option<Vec<String>>,
    token_file: Option<String>,
    tokens_toml: Option<String>,
) -> PyResult<Py<PyAny>> {
    let scope_refs: Vec<&str> = match &scopes {
        Some(v) => v.iter().map(String::as_str).collect(),
        None => curation_utils::social::linkedin::DEFAULT_SCOPES.to_vec(),
    };
    let map = conv(curation_utils::social::linkedin::exchange_code(
        code_or_url,
        client_id.as_deref(),
        client_secret.as_deref(),
        redirect_uri.as_deref(),
        &scope_refs,
        token_file.as_deref(),
        tokens_toml.as_deref(),
    ))?;
    Ok(json_map_to_py_dict(py, &map)?.into_py_any(py)?)
}

#[pyfunction]
#[pyo3(signature = (client_id=None, client_secret=None, redirect_uri=None, scopes=None, token_file=None, tokens_toml=None, timeout_seconds=180))]
#[allow(clippy::too_many_arguments)]
pub fn linkedin_authorize_interactively(
    py: Python<'_>,
    client_id: Option<String>,
    client_secret: Option<String>,
    redirect_uri: Option<String>,
    scopes: Option<Vec<String>>,
    token_file: Option<String>,
    tokens_toml: Option<String>,
    timeout_seconds: u64,
) -> PyResult<Py<PyAny>> {
    let scope_refs: Vec<&str> = match &scopes {
        Some(v) => v.iter().map(String::as_str).collect(),
        None => curation_utils::social::linkedin::DEFAULT_SCOPES.to_vec(),
    };
    let map = conv(curation_utils::social::linkedin::authorize_interactively(
        client_id.as_deref(),
        client_secret.as_deref(),
        redirect_uri.as_deref(),
        &scope_refs,
        token_file.as_deref(),
        tokens_toml.as_deref(),
        timeout_seconds,
    ))?;
    Ok(json_map_to_py_dict(py, &map)?.into_py_any(py)?)
}

#[pyfunction]
#[pyo3(signature = (token_file=None, tokens_toml=None, interactive=false))]
pub fn linkedin_load_access_token(
    token_file: Option<String>,
    tokens_toml: Option<String>,
    interactive: bool,
) -> PyResult<(String, String)> {
    conv(curation_utils::social::linkedin::load_access_token(
        token_file.as_deref(),
        tokens_toml.as_deref(),
        interactive,
    ))
}

#[pyfunction]
#[pyo3(signature = (author_urn, commentary, visibility="PUBLIC", api_version="202610"))]
pub fn linkedin_build_post_request(
    py: Python<'_>,
    author_urn: &str,
    commentary: &str,
    visibility: &str,
    api_version: &str,
) -> PyResult<(Py<PyAny>, Py<PyAny>)> {
    let (hdrs, body) = curation_utils::social::linkedin::build_post_request(
        author_urn,
        commentary,
        visibility,
        api_version,
    )
    .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let hd = PyDict::new(py);
    for (k, v) in hdrs {
        hd.set_item(k, v)?;
    }
    Ok((hd.into_py_any(py)?, json_to_py(py, &body)?))
}

#[pyfunction]
#[pyo3(signature = (access_token, author_urn, commentary, visibility="PUBLIC", api_version="202610"))]
pub fn linkedin_publish_post(
    py: Python<'_>,
    access_token: &str,
    author_urn: &str,
    commentary: &str,
    visibility: &str,
    api_version: &str,
) -> PyResult<Py<PyAny>> {
    let map = conv(curation_utils::social::linkedin::publish_post(
        access_token,
        author_urn,
        commentary,
        visibility,
        api_version,
    ))?;
    Ok(json_map_to_py_dict(py, &map)?.into_py_any(py)?)
}

// ---------- x_post ----------

#[pyfunction]
pub fn x_default_token_file() -> String {
    curation_utils::social::x_post::default_token_file()
}

#[pyfunction]
#[pyo3(signature = (client_id=None, client_secret=None, redirect_uri=None, scopes=None, token_file=None, tokens_toml=None, timeout_seconds=180))]
#[allow(clippy::too_many_arguments)]
pub fn x_authorize_pkce(
    py: Python<'_>,
    client_id: Option<String>,
    client_secret: Option<String>,
    redirect_uri: Option<String>,
    scopes: Option<Vec<String>>,
    token_file: Option<String>,
    tokens_toml: Option<String>,
    timeout_seconds: u64,
) -> PyResult<Py<PyAny>> {
    let scope_refs: Vec<&str> = match &scopes {
        Some(v) => v.iter().map(String::as_str).collect(),
        None => curation_utils::social::x_post::DEFAULT_SCOPES.to_vec(),
    };
    let map = conv(curation_utils::social::x_post::authorize_pkce(
        client_id.as_deref(),
        client_secret.as_deref(),
        redirect_uri.as_deref(),
        &scope_refs,
        token_file.as_deref(),
        tokens_toml.as_deref(),
        timeout_seconds,
    ))?;
    Ok(json_map_to_py_dict(py, &map)?.into_py_any(py)?)
}

#[pyfunction]
#[pyo3(signature = (cached, client_secret=None, token_file=None, tokens_toml=None))]
pub fn x_refresh_pkce_token(
    py: Python<'_>,
    cached: &Bound<'_, PyDict>,
    client_secret: Option<String>,
    token_file: Option<String>,
    tokens_toml: Option<String>,
) -> PyResult<Py<PyAny>> {
    let map = py_dict_to_json_map(cached)?;
    let out = conv(curation_utils::social::x_post::refresh_pkce_token(
        &map,
        client_secret.as_deref(),
        token_file.as_deref(),
        tokens_toml.as_deref(),
    ))?;
    Ok(json_map_to_py_dict(py, &out)?.into_py_any(py)?)
}

#[pyfunction]
#[pyo3(signature = (oauth1_json=None, token_file=None, tokens_toml=None))]
pub fn x_resolve_session_summary(
    py: Python<'_>,
    oauth1_json: Option<String>,
    token_file: Option<String>,
    tokens_toml: Option<String>,
) -> PyResult<(String, Py<PyAny>)> {
    match conv(curation_utils::social::x_post::resolve_auth(
        oauth1_json.as_deref(),
        token_file.as_deref(),
        tokens_toml.as_deref(),
    ))? {
        curation_utils::social::x_post::XAuth::OAuth2(tok) => {
            Ok(("oauth2".to_string(), tok.into_py_any(py)?))
        }
        curation_utils::social::x_post::XAuth::OAuth1(creds) => {
            let d = PyDict::new(py);
            d.set_item("consumer_api_key", creds.consumer_api_key)?;
            d.set_item("consumer_api_secret_key", creds.consumer_api_secret_key)?;
            d.set_item("access_token", creds.access_token)?;
            d.set_item("access_token_secret", creds.access_token_secret)?;
            Ok(("oauth1".to_string(), d.into_py_any(py)?))
        }
    }
}

#[pyfunction]
#[pyo3(signature = (text, reply_to_id=None))]
pub fn x_build_post_payload(
    py: Python<'_>,
    text: &str,
    reply_to_id: Option<String>,
) -> PyResult<Py<PyAny>> {
    let val = curation_utils::social::x_post::build_post_payload(text, reply_to_id.as_deref())
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    json_to_py(py, &val)
}

#[pyfunction]
#[pyo3(signature = (oauth1_json=None, token_file=None, tokens_toml=None))]
pub fn x_whoami(
    py: Python<'_>,
    oauth1_json: Option<String>,
    token_file: Option<String>,
    tokens_toml: Option<String>,
) -> PyResult<Py<PyAny>> {
    let val = conv(curation_utils::social::x_post::whoami(
        oauth1_json.as_deref(),
        token_file.as_deref(),
        tokens_toml.as_deref(),
    ))?;
    json_to_py(py, &val)
}

#[pyfunction]
#[pyo3(signature = (text, reply_to_id=None, oauth1_json=None, token_file=None, tokens_toml=None))]
pub fn x_publish_post(
    py: Python<'_>,
    text: &str,
    reply_to_id: Option<String>,
    oauth1_json: Option<String>,
    token_file: Option<String>,
    tokens_toml: Option<String>,
) -> PyResult<Py<PyAny>> {
    let val = conv(curation_utils::social::x_post::publish_post(
        text,
        reply_to_id.as_deref(),
        oauth1_json.as_deref(),
        token_file.as_deref(),
        tokens_toml.as_deref(),
    ))?;
    json_to_py(py, &val)
}

// ---------- instagram ----------

#[pyfunction]
pub fn ig_default_token_file() -> String {
    curation_utils::social::instagram::default_token_file()
}

#[pyfunction]
pub fn ig_fetch_me(py: Python<'_>, access_token: &str) -> PyResult<Py<PyAny>> {
    let map = conv(curation_utils::social::instagram::fetch_me(access_token))?;
    Ok(json_map_to_py_dict(py, &map)?.into_py_any(py)?)
}

#[pyfunction]
#[pyo3(signature = (code, app_id=None, app_secret=None, redirect_uri=None, token_file=None, tokens_toml=None))]
pub fn ig_authorize_with_code(
    py: Python<'_>,
    code: &str,
    app_id: Option<String>,
    app_secret: Option<String>,
    redirect_uri: Option<String>,
    token_file: Option<String>,
    tokens_toml: Option<String>,
) -> PyResult<Py<PyAny>> {
    let map = conv(curation_utils::social::instagram::authorize_with_code(
        code,
        app_id.as_deref(),
        app_secret.as_deref(),
        redirect_uri.as_deref(),
        token_file.as_deref(),
        tokens_toml.as_deref(),
    ))?;
    Ok(json_map_to_py_dict(py, &map)?.into_py_any(py)?)
}

#[pyfunction]
#[pyo3(signature = (app_id=None, app_secret=None, redirect_uri=None, scopes=None, token_file=None, tokens_toml=None, timeout_seconds=180))]
#[allow(clippy::too_many_arguments)]
pub fn ig_authorize_interactively(
    py: Python<'_>,
    app_id: Option<String>,
    app_secret: Option<String>,
    redirect_uri: Option<String>,
    scopes: Option<Vec<String>>,
    token_file: Option<String>,
    tokens_toml: Option<String>,
    timeout_seconds: u64,
) -> PyResult<Py<PyAny>> {
    let scope_refs: Vec<&str> = match &scopes {
        Some(v) => v.iter().map(String::as_str).collect(),
        None => curation_utils::social::instagram::DEFAULT_SCOPES.to_vec(),
    };
    let map = conv(curation_utils::social::instagram::authorize_interactively(
        app_id.as_deref(),
        app_secret.as_deref(),
        redirect_uri.as_deref(),
        &scope_refs,
        token_file.as_deref(),
        tokens_toml.as_deref(),
        timeout_seconds,
    ))?;
    Ok(json_map_to_py_dict(py, &map)?.into_py_any(py)?)
}

#[pyfunction]
#[pyo3(signature = (token_file=None, tokens_toml=None))]
pub fn ig_load_access_token(
    token_file: Option<String>,
    tokens_toml: Option<String>,
) -> PyResult<(String, String)> {
    conv(curation_utils::social::instagram::load_access_token(
        token_file.as_deref(),
        tokens_toml.as_deref(),
    ))
}

#[pyfunction]
#[pyo3(signature = (image_url, caption))]
pub fn ig_validate_media_params(
    py: Python<'_>,
    image_url: Option<String>,
    caption: &str,
) -> PyResult<Py<PyAny>> {
    let map = curation_utils::social::instagram::validate_media_params(
        image_url.as_deref(),
        caption,
    )
    .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let d = PyDict::new(py);
    for (k, v) in map {
        d.set_item(k, v)?;
    }
    Ok(d.into_py_any(py)?)
}

#[pyfunction]
#[pyo3(signature = (access_token, ig_user_id, image_url, caption, poll_timeout_seconds=60))]
pub fn ig_publish_photo(
    py: Python<'_>,
    access_token: &str,
    ig_user_id: &str,
    image_url: &str,
    caption: &str,
    poll_timeout_seconds: u64,
) -> PyResult<Py<PyAny>> {
    let val = conv(curation_utils::social::instagram::publish_photo(
        access_token,
        ig_user_id,
        image_url,
        caption,
        poll_timeout_seconds,
    ))?;
    json_to_py(py, &val)
}

// ---------- telegram ----------

#[pyfunction]
pub fn tg_default_session_file() -> String {
    curation_utils::social::telegram::default_session_file()
}

#[pyfunction]
#[pyo3(signature = (api_id=None, api_hash=None, phone=None, session_file=None, session_string=None, tokens_toml=None))]
pub fn tg_resolve_credentials(
    py: Python<'_>,
    api_id: Option<String>,
    api_hash: Option<String>,
    phone: Option<String>,
    session_file: Option<String>,
    session_string: Option<String>,
    tokens_toml: Option<String>,
) -> PyResult<Py<PyAny>> {
    let creds = curation_utils::social::telegram::resolve_credentials(
        api_id.as_deref(),
        api_hash.as_deref(),
        phone.as_deref(),
        session_file.as_deref(),
        session_string.as_deref(),
        tokens_toml.as_deref(),
    )
    .map_err(|e| {
        let msg = e.to_string();
        if msg.contains("must be an integer") {
            PyValueError::new_err(msg)
        } else {
            PyRuntimeError::new_err(msg)
        }
    })?;
    let val = serde_json::to_value(creds).map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
    json_to_py(py, &val)
}

#[pyfunction]
pub fn tg_load_sync_state(py: Python<'_>, state_file: &str) -> PyResult<Py<PyAny>> {
    let map = conv(curation_utils::social::telegram::load_sync_state(
        Path::new(state_file),
    ))?;
    Ok(json_map_to_py_dict(py, &map)?.into_py_any(py)?)
}

#[pyfunction]
pub fn tg_save_sync_state(state_file: &str, state: &Bound<'_, PyDict>) -> PyResult<String> {
    let map = py_dict_to_json_map(state)?;
    let p = conv(curation_utils::social::telegram::save_sync_state(
        Path::new(state_file),
        &map,
    ))?;
    Ok(p.to_string_lossy().into_owned())
}

#[pyfunction]
#[pyo3(signature = (state_file, chat_keys, records, title=""))]
pub fn tg_update_sync_state_from_records(
    py: Python<'_>,
    state_file: &str,
    chat_keys: Vec<String>,
    records: Vec<Bound<'_, PyDict>>,
    title: &str,
) -> PyResult<Py<PyAny>> {
    let mut recs = Vec::with_capacity(records.len());
    for r in &records {
        recs.push(py_dict_to_json_map(r)?);
    }
    let entry = conv(
        curation_utils::social::telegram::update_sync_state_from_records(
            Path::new(state_file),
            &chat_keys,
            &recs,
            title,
        ),
    )?;
    Ok(json_map_to_py_dict(py, &entry)?.into_py_any(py)?)
}

#[pyfunction]
#[pyo3(signature = (name, fallback_stem))]
pub fn tg_sanitize_filename(name: Option<String>, fallback_stem: &str) -> String {
    curation_utils::social::telegram::sanitize_filename(name.as_deref(), fallback_stem)
}

#[pyfunction]
#[pyo3(signature = (doc_info))]
pub fn tg_is_pdf_document(doc_info: Option<&Bound<'_, PyDict>>) -> PyResult<bool> {
    let map = match doc_info {
        Some(d) => Some(py_dict_to_json_map(d)?),
        None => None,
    };
    Ok(curation_utils::social::telegram::is_pdf_document(
        map.as_ref(),
    ))
}

#[pyfunction]
#[pyo3(signature = (doc_info, pdfs_only=false, extensions=vec![]))]
pub fn tg_matches_extension_filter(
    doc_info: Option<&Bound<'_, PyDict>>,
    pdfs_only: bool,
    extensions: Vec<String>,
) -> PyResult<bool> {
    let map = match doc_info {
        Some(d) => Some(py_dict_to_json_map(d)?),
        None => None,
    };
    Ok(curation_utils::social::telegram::matches_extension_filter(
        map.as_ref(),
        pdfs_only,
        &extensions,
    ))
}

#[pyfunction]
#[pyo3(signature = (out_dir, filename, msg_id, expected_size=0))]
pub fn tg_plan_download_path(
    out_dir: &str,
    filename: &str,
    msg_id: i64,
    expected_size: u64,
) -> (String, bool) {
    let (p, skip) = curation_utils::social::telegram::plan_download_path(
        Path::new(out_dir),
        filename,
        msg_id,
        expected_size,
    );
    (p.to_string_lossy().into_owned(), skip)
}

#[pyfunction]
pub fn tg_select_dialog_match(
    py: Python<'_>,
    dialogs: Vec<Bound<'_, PyDict>>,
    query: &str,
) -> PyResult<Py<PyAny>> {
    let mut vec = Vec::with_capacity(dialogs.len());
    for d in &dialogs {
        vec.push(py_dict_to_json_map(d)?);
    }
    let matched = curation_utils::social::telegram::select_dialog_match(&vec, query)
        .map_err(|e| {
            let msg = e.to_string();
            if msg.contains("non-empty") {
                PyValueError::new_err(msg)
            } else {
                PyRuntimeError::new_err(msg)
            }
        })?;
    Ok(json_map_to_py_dict(py, &matched)?.into_py_any(py)?)
}

#[pyfunction]
pub fn tg_format_size(size_bytes: u64) -> String {
    curation_utils::social::telegram::format_size(size_bytes)
}

fn creds_from_py(d: &Bound<'_, PyDict>) -> PyResult<curation_utils::social::telegram::TelegramCredentials> {
    let map = py_dict_to_json_map(d)?;
    serde_json::from_value(serde_json::Value::Object(map))
        .map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (creds, use_qr=false, timeout_seconds=180))]
pub fn tg_auth(
    py: Python<'_>,
    creds: &Bound<'_, PyDict>,
    use_qr: bool,
    timeout_seconds: u64,
) -> PyResult<Py<PyAny>> {
    let c = creds_from_py(creds)?;
    let me = conv(curation_utils::social::telegram::auth_sync(
        &c,
        use_qr,
        timeout_seconds,
    ))?;
    Ok(json_map_to_py_dict(py, &me)?.into_py_any(py)?)
}

#[pyfunction]
pub fn tg_whoami(py: Python<'_>, creds: &Bound<'_, PyDict>) -> PyResult<Py<PyAny>> {
    let c = creds_from_py(creds)?;
    let me = conv(curation_utils::social::telegram::whoami_sync(&c))?;
    Ok(json_map_to_py_dict(py, &me)?.into_py_any(py)?)
}

#[pyfunction]
#[pyo3(signature = (creds, query=None, channels_only=false, limit=100))]
pub fn tg_list_dialogs(
    py: Python<'_>,
    creds: &Bound<'_, PyDict>,
    query: Option<String>,
    channels_only: bool,
    limit: usize,
) -> PyResult<Vec<Py<PyAny>>> {
    let c = creds_from_py(creds)?;
    let rows = conv(curation_utils::social::telegram::list_dialogs_sync(
        &c,
        query.as_deref(),
        channels_only,
        limit,
    ))?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push(json_map_to_py_dict(py, &r)?.into_py_any(py)?);
    }
    Ok(out)
}

#[pyfunction]
#[pyo3(signature = (creds, min_msgs=4, sample_limit=20, max_dialogs=0, only_named=true))]
pub fn tg_audit_user_dms(
    py: Python<'_>,
    creds: &Bound<'_, PyDict>,
    min_msgs: usize,
    sample_limit: usize,
    max_dialogs: usize,
    only_named: bool,
) -> PyResult<Vec<Py<PyAny>>> {
    let c = creds_from_py(creds)?;
    let rows = py.detach(|| {
        curation_utils::social::telegram::audit_user_dms_sync(
            &c,
            min_msgs,
            sample_limit,
            max_dialogs,
            only_named,
        )
    });
    let rows = conv(rows)?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push(json_map_to_py_dict(py, &r)?.into_py_any(py)?);
    }
    Ok(out)
}

#[pyfunction]
#[pyo3(signature = (creds, chat, search=None, limit=50, min_id=0, max_id=0, after=None, before=None, pdfs_only=false, media_only=false, extensions=vec![], state_file=None))]
#[allow(clippy::too_many_arguments)]
pub fn tg_fetch_messages(
    py: Python<'_>,
    creds: &Bound<'_, PyDict>,
    chat: &str,
    search: Option<String>,
    limit: usize,
    min_id: i32,
    max_id: i32,
    after: Option<String>,
    before: Option<String>,
    pdfs_only: bool,
    media_only: bool,
    extensions: Vec<String>,
    state_file: Option<String>,
) -> PyResult<Vec<Py<PyAny>>> {
    let c = creds_from_py(creds)?;
    let rows = conv(curation_utils::social::telegram::fetch_messages_sync(
        &c,
        chat,
        search.as_deref(),
        limit,
        min_id,
        max_id,
        after.as_deref(),
        before.as_deref(),
        pdfs_only,
        media_only,
        &extensions,
        state_file.as_deref().map(Path::new),
    ))?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push(json_map_to_py_dict(py, &r)?.into_py_any(py)?);
    }
    Ok(out)
}

#[pyfunction]
#[pyo3(signature = (creds, chat, out_dir, search=None, limit=0, min_id=0, max_id=0, after=None, before=None, pdfs_only=false, extensions=vec![], write_manifest=true, dry_run=false, state_file=None, retries=3, stall_timeout=120.0, file_timeout=None))]
#[allow(clippy::too_many_arguments)]
pub fn tg_download_documents(
    py: Python<'_>,
    creds: &Bound<'_, PyDict>,
    chat: &str,
    out_dir: &str,
    search: Option<String>,
    limit: usize,
    min_id: i32,
    max_id: i32,
    after: Option<String>,
    before: Option<String>,
    pdfs_only: bool,
    extensions: Vec<String>,
    write_manifest: bool,
    dry_run: bool,
    state_file: Option<String>,
    retries: usize,
    stall_timeout: f64,
    file_timeout: Option<f64>,
) -> PyResult<Py<PyAny>> {
    let c = creds_from_py(creds)?;
    let res = conv(curation_utils::social::telegram::download_documents_sync(
        &c,
        chat,
        Path::new(out_dir),
        search.as_deref(),
        limit,
        min_id,
        max_id,
        after.as_deref(),
        before.as_deref(),
        pdfs_only,
        &extensions,
        write_manifest,
        dry_run,
        state_file.as_deref().map(Path::new),
        retries,
        stall_timeout,
        file_timeout,
    ))?;
    Ok(json_map_to_py_dict(py, &res)?.into_py_any(py)?)
}

#[pyfunction]
#[pyo3(signature = (creds, chat, text, reply_to=None))]
pub fn tg_send_message(
    py: Python<'_>,
    creds: &Bound<'_, PyDict>,
    chat: &str,
    text: &str,
    reply_to: Option<i32>,
) -> PyResult<Py<PyAny>> {
    let c = creds_from_py(creds)?;
    let res = conv(curation_utils::social::telegram::send_message_sync(
        &c, chat, text, reply_to,
    ))?;
    Ok(json_map_to_py_dict(py, &res)?.into_py_any(py)?)
}
