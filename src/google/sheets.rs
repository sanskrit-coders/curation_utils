//! Google Sheets v4 helper backed by `google-sheets4` and `yup-oauth2`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use google_sheets4::Sheets;

use crate::file_helper::FileHelperError;
use crate::google::api_helper::{build_authenticator, build_https_connector};

pub type Result<T> = std::result::Result<T, FileHelperError>;

fn sheets_err(msg: impl Into<String>) -> FileHelperError {
    FileHelperError::Fatal(msg.into())
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(FileHelperError::Io)
}

pub fn get_sheet_values(
    spreadsheet_id: &str,
    worksheet_name: &str,
    google_key: &Path,
) -> Result<Vec<Vec<String>>> {
    let rt = runtime()?;
    let connector = build_https_connector()?;
    let client = google_sheets4::hyper_util::client::legacy::Client::builder(
        google_sheets4::hyper_util::rt::TokioExecutor::new(),
    )
    .build(connector);
    let scopes = [
        "https://www.googleapis.com/auth/spreadsheets.readonly",
        "https://www.googleapis.com/auth/drive.readonly",
    ];
    let is_sa = google_key.to_string_lossy().contains("service_account");
    let auth = if is_sa {
        rt.block_on(build_authenticator(
            Some(google_key),
            None,
            None,
            &scopes,
            false,
        ))?
    } else {
        let tok_path = google_key
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("sheets_tokens.json");
        rt.block_on(build_authenticator(
            None,
            Some(&tok_path),
            Some(google_key),
            &scopes,
            true,
        ))?
    };

    let hub = Sheets::new(client, auth);
    let range = if worksheet_name.contains('\'') || worksheet_name.contains(' ') {
        format!("'{}'", worksheet_name.replace('\'', "''"))
    } else {
        worksheet_name.to_string()
    };
    let (_, resp) = rt
        .block_on(hub.spreadsheets().values_get(spreadsheet_id, &range).doit())
        .map_err(|e| sheets_err(format!("Sheets values_get failed: {e}")))?;

    let rows = resp
        .values
        .unwrap_or_default()
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|cell| match cell {
                    serde_json::Value::String(s) => s,
                    serde_json::Value::Null => String::new(),
                    other => other.to_string(),
                })
                .collect()
        })
        .collect();
    Ok(rows)
}

#[derive(Debug, Clone)]
pub struct IndexSheet {
    pub id_column: String,
    pub headers: Vec<String>,
    pub rows: BTreeMap<String, BTreeMap<String, String>>,
}

impl IndexSheet {
    pub fn from_values(mut values: Vec<Vec<String>>, id_column: &str) -> Result<Self> {
        if values.is_empty() {
            return Err(sheets_err("Spreadsheet worksheet is empty"));
        }
        let headers = values.remove(0);
        let id_idx = headers
            .iter()
            .position(|h| h == id_column)
            .ok_or_else(|| sheets_err(format!("Column {id_column:?} not found in headers")))?;
        let mut rows = BTreeMap::new();
        for row in values {
            let key = row.get(id_idx).cloned().unwrap_or_default();
            let mut rec = BTreeMap::new();
            for (i, h) in headers.iter().enumerate() {
                if i != id_idx {
                    rec.insert(h.clone(), row.get(i).cloned().unwrap_or_default());
                }
            }
            rows.insert(key, rec);
        }
        Ok(Self {
            id_column: id_column.to_string(),
            headers,
            rows,
        })
    }

    pub fn load(spreadsheet_id: &str, worksheet_name: &str, google_key: &Path, id_column: &str) -> Result<Self> {
        let values = get_sheet_values(spreadsheet_id, worksheet_name, google_key)?;
        Self::from_values(values, id_column)
    }

    pub fn get_value(&self, id: &str, column_name: &str) -> Option<&str> {
        self.rows
            .get(id)
            .and_then(|r| r.get(column_name))
            .map(String::as_str)
    }
}

pub fn sanitize_sheet_filename(raw: &str) -> String {
    let re = regex::Regex::new("[^a-zA-Z0-9]+").unwrap();
    re.replace_all(raw.trim(), "-").into_owned()
}

pub fn download_sheet_urls(
    urls_and_names: &[(String, String)],
    destination_dir: &Path,
    skip_existing: bool,
) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(destination_dir)?;
    let client = reqwest::blocking::Client::new();
    let mut out_files = Vec::new();
    for (url, base_name) in urls_and_names {
        let ext = Path::new(url.split('?').next().unwrap_or(url))
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| format!(".{s}"))
            .unwrap_or_default();
        let out_file = destination_dir.join(format!("{base_name}{ext}"));
        if skip_existing && out_file.exists() {
            continue;
        }
        let resp = client
            .get(url)
            .send()
            .map_err(|e| sheets_err(format!("Download {url} failed: {e}")))?;
        let bytes = resp
            .bytes()
            .map_err(|e| sheets_err(format!("Read {url} failed: {e}")))?;
        std::fs::write(&out_file, &bytes)?;
        out_files.push(out_file);
    }
    Ok(out_files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_index_sheet_from_values() {
        let vals = vec![
            vec!["id".into(), "title".into()],
            vec!["01".into(), "Rig".into()],
        ];
        let sheet = IndexSheet::from_values(vals, "id").unwrap();
        assert_eq!(sheet.get_value("01", "title"), Some("Rig"));
        assert_eq!(sheet.get_value("99", "title"), None);
        assert_eq!(sanitize_sheet_filename("foo bar!baz"), "foo-bar-baz");
    }
}
