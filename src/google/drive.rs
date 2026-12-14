//! Google Drive v3 helper backed by `google-drive3` and `yup-oauth2`.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use google_drive3::api::File as DriveFile;
use google_drive3::DriveHub;
use http_body_util::BodyExt;

use crate::file_helper::FileHelperError;
use crate::google::api_helper::{
    build_authenticator, build_https_connector, HttpsClientConnector,
};

pub type Result<T> = std::result::Result<T, FileHelperError>;

pub const DEFAULT_SERVICE_ACCOUNT_KEY: &str =
    "/home/vvasuki/gitland/vvasuki-git/sysconf/kunchikA/google/proofing/service_account_key.json";
pub const DEFAULT_FOLDER_KEY: &str = "0B1_QBT-hoqqVa0xDRHFmM2EzWUk";

fn drive_err(msg: impl Into<String>) -> FileHelperError {
    FileHelperError::Fatal(msg.into())
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(FileHelperError::Io)
}

pub struct DriveClient {
    pub google_key: PathBuf,
    pub folder_key: String,
    hub: DriveHub<HttpsClientConnector>,
    rt: tokio::runtime::Runtime,
}

impl DriveClient {
    pub fn new(google_key: Option<&Path>, folder_key: Option<&str>) -> Result<Self> {
        let key_path = google_key
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_SERVICE_ACCOUNT_KEY));
        let folder = folder_key.unwrap_or(DEFAULT_FOLDER_KEY).to_string();

        let rt = runtime()?;
        let connector = build_https_connector()?;
        let client = google_drive3::hyper_util::client::legacy::Client::builder(
            google_drive3::hyper_util::rt::TokioExecutor::new(),
        )
        .build(connector);

        let key_str = key_path.to_string_lossy();
        let is_sa = key_str.contains("service_account");
        let scopes = ["https://www.googleapis.com/auth/drive"];
        let auth = if is_sa {
            rt.block_on(build_authenticator(
                Some(&key_path),
                None,
                None,
                &scopes,
                false,
            ))?
        } else {
            let tok_path = key_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join("tokens.json");
            rt.block_on(build_authenticator(
                None,
                Some(&tok_path),
                Some(&key_path),
                &scopes,
                true,
            ))?
        };
        let hub = DriveHub::new(client, auth);
        Ok(Self {
            google_key: key_path,
            folder_key: folder,
            hub,
            rt,
        })
    }

    pub fn upload(
        &self,
        local_file_path: &Path,
        mime_str: &str,
        max_retries: usize,
    ) -> Result<serde_json::Value> {
        let filename = local_file_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("upload.bin")
            .to_string();
        let mime_type: mime::Mime = mime_str
            .parse()
            .map_err(|e| drive_err(format!("Invalid mime {mime_str}: {e}")))?;

        let attempts = max_retries.max(1);
        for attempt in 1..=attempts {
            let req = DriveFile {
                name: Some(filename.clone()),
                mime_type: Some(mime_str.to_string()),
                parents: Some(vec![self.folder_key.clone()]),
                ..Default::default()
            };
            let file = File::open(local_file_path)?;
            let res = self.rt.block_on(
                self.hub
                    .files()
                    .create(req)
                    .supports_all_drives(true)
                    .upload_resumable(file, mime_type.clone()),
            );
            match res {
                Ok((_, created)) => {
                    return serde_json::to_value(created)
                        .map_err(|e| drive_err(format!("JSON serialize failed: {e}")));
                }
                Err(e) if attempt < attempts => {
                    std::thread::sleep(Duration::from_secs(2u64.pow(attempt as u32)));
                    let _ = e;
                }
                Err(e) => {
                    return Err(drive_err(format!("Drive upload failed: {e}")));
                }
            }
        }
        unreachable!()
    }

    pub fn download_text(
        &self,
        local_file_path: &Path,
        file_id: &str,
        mime_type: &str,
        max_retries: usize,
    ) -> Result<()> {
        let attempts = max_retries.max(1);
        for attempt in 1..=attempts {
            let res = self
                .rt
                .block_on(self.hub.files().export(file_id, mime_type).doit());
            match res {
                Ok(resp) => {
                    let bytes = self
                        .rt
                        .block_on(resp.into_body().collect())
                        .map_err(|e| drive_err(format!("Drive export body failed: {e}")))?
                        .to_bytes();
                    let mut out = File::create(local_file_path)?;
                    out.write_all(&bytes)?;
                    return Ok(());
                }
                Err(e) if attempt < attempts => {
                    std::thread::sleep(Duration::from_secs(2));
                    let _ = e;
                }
                Err(e) => {
                    return Err(drive_err(format!("Drive export failed: {e}")));
                }
            }
        }
        Ok(())
    }

    pub fn delete_file(&self, file_id: &str, max_retries: usize) -> Result<()> {
        let attempts = max_retries.max(1);
        for attempt in 1..=attempts {
            let res = self.rt.block_on(self.hub.files().delete(file_id).doit());
            match res {
                Ok(_) => return Ok(()),
                Err(_) if attempt < attempts => {
                    std::thread::sleep(Duration::from_secs(2));
                }
                Err(e) => {
                    eprintln!("Failed to delete remote file {file_id}: {e}");
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    pub fn ocr_file(&self, local_file_path: &Path, ocr_file_path: Option<&Path>) -> Result<()> {
        let default_ocr = PathBuf::from(format!("{}.txt", local_file_path.display()));
        let out_path = ocr_file_path.unwrap_or(&default_ocr);
        if out_path.exists() {
            return Ok(());
        }
        let uploaded = self.upload(local_file_path, "application/vnd.google-apps.document", 2)?;
        let file_id = uploaded["id"]
            .as_str()
            .ok_or_else(|| drive_err("Drive upload response missing id"))?
            .to_string();
        let dl_res = self.download_text(out_path, &file_id, "text/markdown", 5);
        let _ = self.delete_file(&file_id, 3);
        dl_res
    }
}
