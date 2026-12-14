//! HTTP backoff fetching, HTML parsing (`scraper`), and WebDriver (`thirtyfour`) helpers.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use rand::Rng;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use scraper::{Html, Selector};
use thirtyfour::prelude::*;

use crate::file_helper::{self, FileHelperError};

pub type Result<T> = std::result::Result<T, FileHelperError>;

fn scrape_err(msg: impl Into<String>) -> FileHelperError {
    FileHelperError::Fatal(msg.into())
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(FileHelperError::Io)
}

static CHROME_LAUNCH_MUTEX: OnceLock<Mutex<()>> = OnceLock::new();

pub fn chrome_launch_mutex() -> &'static Mutex<()> {
    CHROME_LAUNCH_MUTEX.get_or_init(|| Mutex::new(()))
}

pub fn user_agent_choices() -> &'static [&'static str] {
    &[
        "Mozilla/5.0 (Linux; Android 5.1.1; SM-G928X Build/LMY47X) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/47.0.2526.83 Mobile Safari/537.36",
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/94.0.4606.61 Safari/537.36",
        "Mozilla/5.0 (X11; Ubuntu; Linux x86_64; rv:52.0) Gecko/20100101 Firefox/52.0",
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/15.0 Safari/605.1.15",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/94.0.4606.81 Safari/537.36 OPR/80.0.4170.63",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/94.0.4606.81 Safari/537.36 Edg/94.0.992.47",
        "Mozilla/5.0 (Windows NT 10.0; WOW64; Trident/7.0; rv:11.0) like Gecko",
    ]
}

pub fn sleep_approx(duration: f64, jitter: f64) {
    if duration > 0.0 {
        std::thread::sleep(Duration::from_secs_f64(duration));
    }
    if jitter > 0.0 {
        let extra = rand::rng().random_range(0.0..jitter);
        std::thread::sleep(Duration::from_secs_f64(extra));
    }
}

pub fn find_chrome_binary() -> Option<String> {
    let candidates = [
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
        "chrome",
    ];
    let path_var = std::env::var_os("PATH")?;
    for name in candidates {
        for dir in std::env::split_paths(&path_var) {
            let full = dir.join(name);
            if full.is_file() {
                return Some(full.to_string_lossy().into_owned());
            }
        }
    }
    None
}

pub fn get_base_url(url: &str, with_trailing_slash: bool) -> String {
    let Ok(parsed) = url::Url::parse(url) else {
        return String::new();
    };
    let Some(host) = parsed.host_str() else {
        return String::new();
    };
    let port_part = parsed
        .port()
        .map(|p| format!(":{p}"))
        .unwrap_or_default();
    let base = format!("{}://{}{}", parsed.scheme(), host, port_part);
    if with_trailing_slash {
        format!("{base}/")
    } else {
        base
    }
}

pub fn clean_url(url: &str) -> String {
    if let Some((head, _)) = url.rsplit_once('#') {
        head.to_string()
    } else {
        url.to_string()
    }
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status_code: u16,
    pub url: String,
    pub text: String,
    pub bytes: Vec<u8>,
    pub headers: HashMap<String, String>,
}

fn random_headers() -> HeaderMap {
    let uas = user_agent_choices();
    let ua = uas[rand::rng().random_range(0..uas.len())];
    let mut hm = HeaderMap::new();
    hm.insert(
        HeaderName::from_static("user-agent"),
        HeaderValue::from_str(ua).unwrap_or_else(|_| HeaderValue::from_static("Mozilla/5.0")),
    );
    hm.insert(
        HeaderName::from_static("accept"),
        HeaderValue::from_static(
            "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
        ),
    );
    hm.insert(
        HeaderName::from_static("cache-control"),
        HeaderValue::from_static("no-cache"),
    );
    hm.insert(
        HeaderName::from_static("pragma"),
        HeaderValue::from_static("no-cache"),
    );
    hm
}

pub fn get_url_with_requests_lib(url: &str) -> Result<HttpResponse> {
    get_url_backoffed(url, "GET", 30.0, false)
}

pub fn get_url_backoffed(
    url: &str,
    method: &str,
    timeout_secs: f64,
    retry_on_404: bool,
) -> Result<HttpResponse> {
    let client = reqwest::blocking::Client::builder()
        .danger_accept_invalid_certs(true)
        .redirect(reqwest::redirect::Policy::limited(10))
        .timeout(Duration::from_secs_f64(timeout_secs.max(1.0)))
        .build()
        .map_err(|e| scrape_err(e.to_string()))?;

    let max_tries = 5u32;
    let mut last_err: Option<String> = None;

    for attempt in 1..=max_tries {
        let req = if method.eq_ignore_ascii_case("POST") {
            client.post(url)
        } else {
            client.get(url)
        }
        .headers(random_headers());

        match req.send() {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let final_url = resp.url().to_string();
                let mut hdrs = HashMap::new();
                for (k, v) in resp.headers() {
                    if let Ok(vs) = v.to_str() {
                        hdrs.insert(k.to_string(), vs.to_string());
                    }
                }
                let bytes = resp.bytes().map(|b| b.to_vec()).unwrap_or_default();
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let should_retry_status = (400..523).contains(&status)
                    && status != 403
                    && status != 503
                    && (retry_on_404 || status != 404);
                let out = HttpResponse {
                    status_code: status,
                    url: final_url,
                    text,
                    bytes,
                    headers: hdrs,
                };
                if should_retry_status && attempt < max_tries {
                    let wait = (2u64.pow(attempt)).min(300);
                    std::thread::sleep(Duration::from_secs(wait));
                    continue;
                }
                return Ok(out);
            }
            Err(e) => {
                last_err = Some(e.to_string());
                if attempt < max_tries {
                    let wait = (2u64.pow(attempt)).min(60);
                    std::thread::sleep(Duration::from_secs(wait));
                }
            }
        }
    }

    Err(scrape_err(
        last_err.unwrap_or_else(|| format!("Failed fetching {url}")),
    ))
}

pub fn get_html(url: &str, retry_on_404: bool) -> Result<(Option<String>, Option<HttpResponse>)> {
    let cleaned = clean_url(&url.replace("file://", ""));
    if cleaned.starts_with('/') {
        let text = match std::fs::read_to_string(&cleaned) {
            Ok(t) => t,
            Err(_) => {
                file_helper::unicodify(Path::new(&cleaned))?;
                std::fs::read_to_string(&cleaned)?
            }
        };
        return Ok((Some(text), None));
    }
    let resp = get_url_backoffed(&cleaned, "GET", 30.0, retry_on_404)?;
    if (400..600).contains(&resp.status_code) {
        return Ok((None, Some(resp)));
    }
    let html = resp.text.clone();
    Ok((Some(html), Some(resp)))
}

pub fn get_post_html(url: &str, timeout_secs: f64, retry_on_404: bool) -> Result<String> {
    let resp = get_url_backoffed(url, "POST", timeout_secs, retry_on_404)?;
    Ok(resp.text)
}

pub fn select_texts(html: &str, css: &str) -> Result<Vec<String>> {
    let doc = Html::parse_document(html);
    let sel = Selector::parse(css).map_err(|e| scrape_err(format!("Bad CSS selector {css}: {e:?}")))?;
    Ok(doc
        .select(&sel)
        .map(|el| el.text().collect::<Vec<_>>().join(""))
        .collect())
}

pub fn select_attrs(html: &str, css: &str, attr: &str) -> Result<Vec<String>> {
    let doc = Html::parse_document(html);
    let sel = Selector::parse(css).map_err(|e| scrape_err(format!("Bad CSS selector {css}: {e:?}")))?;
    Ok(doc
        .select(&sel)
        .filter_map(|el| el.value().attr(attr).map(str::to_string))
        .collect())
}

pub struct BrowserSession {
    driver: Option<WebDriver>,
    rt: Arc<tokio::runtime::Runtime>,
}

impl BrowserSession {
    pub fn new_chrome(headless: bool) -> Result<Self> {
        let rt = Arc::new(runtime()?);
        let _guard = chrome_launch_mutex().lock().unwrap();
        let mut caps = DesiredCapabilities::chrome();
        if let Some(bin) = find_chrome_binary() {
            caps.set_binary(&bin)
                .map_err(|e| scrape_err(format!("set_binary failed: {e}")))?;
        }
        if headless {
            caps.add_arg("--headless=new")
                .map_err(|e| scrape_err(e.to_string()))?;
        }
        caps.add_arg("--no-sandbox")
            .map_err(|e| scrape_err(e.to_string()))?;
        let manager = thirtyfour::manager::WebDriverManager::builder().build();
        let driver = rt
            .block_on(manager.launch(caps))
            .map_err(|e| scrape_err(format!("Chrome WebDriver launch failed: {e}")))?;
        Ok(Self {
            driver: Some(driver),
            rt,
        })
    }

    pub fn new_firefox(headless: bool) -> Result<Self> {
        let rt = Arc::new(runtime()?);
        let _guard = chrome_launch_mutex().lock().unwrap();
        let mut caps = DesiredCapabilities::firefox();
        if headless {
            caps.set_headless()
                .map_err(|e| scrape_err(e.to_string()))?;
        }
        let manager = thirtyfour::manager::WebDriverManager::builder().build();
        let driver = rt
            .block_on(manager.launch(caps))
            .map_err(|e| scrape_err(format!("Firefox WebDriver launch failed: {e}")))?;
        Ok(Self {
            driver: Some(driver),
            rt,
        })
    }

    fn driver(&self) -> Result<&WebDriver> {
        self.driver
            .as_ref()
            .ok_or_else(|| scrape_err("BrowserSession already closed"))
    }

    pub fn get(&self, url: &str) -> Result<()> {
        let d = self.driver()?;
        self.rt
            .block_on(d.goto(url))
            .map_err(|e| scrape_err(format!("goto({url}) failed: {e}")))
    }

    pub fn title(&self) -> Result<String> {
        let d = self.driver()?;
        self.rt
            .block_on(d.title())
            .map_err(|e| scrape_err(e.to_string()))
    }

    pub fn page_source(&self) -> Result<String> {
        let d = self.driver()?;
        self.rt
            .block_on(d.source())
            .map_err(|e| scrape_err(e.to_string()))
    }

    pub fn accept_alert(&self) -> Result<()> {
        let d = self.driver()?;
        let _ = self.rt.block_on(d.accept_alert());
        Ok(())
    }

    pub fn execute_script(&self, script: &str, args: Vec<serde_json::Value>) -> Result<serde_json::Value> {
        let d = self.driver()?;
        match self.rt.block_on(d.execute(script, args.clone())) {
            Ok(ret) => Ok(ret.json().clone()),
            Err(_) => {
                let _ = self.rt.block_on(d.accept_alert());
                let ret = self
                    .rt
                    .block_on(d.execute(script, args))
                    .map_err(|e| scrape_err(format!("execute_script failed: {e}")))?;
                Ok(ret.json().clone())
            }
        }
    }

    pub fn navigate_handling_privacy(&self, url: &str) -> Result<()> {
        self.get(url)?;
        let d = self.driver()?;
        if let Ok(btn) = self.rt.block_on(
            d.query(By::Id("proceed-button"))
                .wait(Duration::from_secs(5), Duration::from_millis(250))
                .first(),
        ) {
            let _ = self.rt.block_on(btn.click());
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if let Ok(t) = self.title() {
                if !t.is_empty() && !t.to_lowercase().contains("privacy") {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Ok(())
    }

    pub fn scroll_until_stable(
        &self,
        url: Option<&str>,
        scroll_pause: f64,
        element_css: &str,
        scroll_btn_css: Option<&str>,
        stable_checks: usize,
        timeout_secs: f64,
    ) -> Result<String> {
        if let Some(u) = url {
            self.get(u)?;
        }
        let d = self.driver()?;
        let _ = self.rt.block_on(
            d.query(By::Css(element_css))
                .wait(Duration::from_secs(20), Duration::from_millis(250))
                .first(),
        );
        let element_js = if element_css != "body" {
            format!("document.querySelector('{element_css}')")
        } else {
            "document.documentElement".to_string()
        };

        let mut last_height: Option<i64> = self
            .execute_script(&format!("return {element_js}.scrollHeight"), vec![])
            .ok()
            .and_then(|v| v.as_i64());
        let mut last_text_len: Option<i64> = self
            .execute_script(
                &format!("return (document.querySelector('{element_css}') || document.documentElement).innerText.length"),
                vec![],
            )
            .ok()
            .and_then(|v| v.as_i64());

        let mut stable_h = 0usize;
        let mut stable_t = 0usize;
        let start = Instant::now();

        loop {
            if start.elapsed().as_secs_f64() > timeout_secs {
                break;
            }
            if let Some(btn_css) = scroll_btn_css {
                if let Ok(btn) = self.rt.block_on(d.find(By::Css(btn_css))) {
                    if self.rt.block_on(btn.click()).is_err() {
                        let _ = self.execute_script(
                            &format!("var b = document.querySelector('{btn_css}'); if (b) b.click();"),
                            vec![],
                        );
                    }
                }
            }
            if element_css == "body" {
                let _ = self.execute_script(
                    "window.scrollTo(0, document.documentElement.scrollHeight);",
                    vec![],
                );
            } else {
                let _ = self.execute_script(
                    &format!("var el = document.querySelector('{element_css}'); if (el) el.scrollTop = el.scrollHeight;"),
                    vec![],
                );
            }

            std::thread::sleep(Duration::from_secs_f64(scroll_pause.max(0.1)));

            let new_h = self
                .execute_script(&format!("return {element_js}.scrollHeight"), vec![])
                .ok()
                .and_then(|v| v.as_i64());
            let new_t = self
                .execute_script(
                    &format!("return (document.querySelector('{element_css}') || document.documentElement).innerText.length"),
                    vec![],
                )
                .ok()
                .and_then(|v| v.as_i64());

            stable_h = match (last_height, new_h) {
                (Some(lh), Some(nh)) if nh <= lh => stable_h + 1,
                _ => 0,
            };
            stable_t = match (last_text_len, new_t) {
                (Some(lt), Some(nt)) if nt <= lt => stable_t + 1,
                _ => 0,
            };
            last_height = new_h;
            last_text_len = new_t;

            if stable_h >= stable_checks && stable_t >= stable_checks {
                break;
            }
        }
        self.page_source()
    }

    pub fn close(&mut self) {
        if let Some(d) = self.driver.take() {
            let _ = self.rt.block_on(d.quit());
        }
    }
}

impl Drop for BrowserSession {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_url_helpers_and_scraper_selectors() {
        assert_eq!(get_base_url("https://example.com/a/b?x=1", false), "https://example.com");
        assert_eq!(get_base_url("https://example.com/a/b", true), "https://example.com/");
        assert_eq!(clean_url("https://example.com/p#frag"), "https://example.com/p");
        let html = "<div><a href='/x'>Link</a></div>";
        assert_eq!(select_texts(html, "a").unwrap(), vec!["Link"]);
        assert_eq!(select_attrs(html, "a", "href").unwrap(), vec!["/x"]);
    }
}
