use std::sync::Mutex;

use pyo3::prelude::*;
use pyo3::types::PyDict;
use pyo3::IntoPyObjectExt;

use crate::conv;
use crate::json_conv::{json_to_py, py_to_json};

#[pyfunction]
#[pyo3(signature = (duration, jitter=0.0))]
pub fn scrape_sleep_approx(duration: f64, jitter: f64) {
    curation_utils::scraping::sleep_approx(duration, jitter);
}

#[pyfunction]
pub fn scrape_find_chrome_binary() -> Option<String> {
    curation_utils::scraping::find_chrome_binary()
}

#[pyfunction]
#[pyo3(signature = (url, with_trailing_slash=false))]
pub fn scrape_get_base_url(url: &str, with_trailing_slash: bool) -> String {
    curation_utils::scraping::get_base_url(url, with_trailing_slash)
}

#[pyfunction]
pub fn scrape_clean_url(url: &str) -> String {
    curation_utils::scraping::clean_url(url)
}

fn resp_to_dict(
    py: Python<'_>,
    resp: &curation_utils::scraping::HttpResponse,
) -> PyResult<Py<PyAny>> {
    let d = PyDict::new(py);
    d.set_item("status_code", resp.status_code)?;
    d.set_item("url", &resp.url)?;
    d.set_item("text", &resp.text)?;
    d.set_item("content", resp.bytes.as_slice())?;
    let hdrs = PyDict::new(py);
    for (k, v) in &resp.headers {
        hdrs.set_item(k, v)?;
    }
    d.set_item("headers", hdrs)?;
    Ok(d.into_py_any(py)?)
}

#[pyfunction]
#[pyo3(signature = (url, method="GET", timeout=30.0, retry_on_404=false))]
pub fn scrape_get_url(
    py: Python<'_>,
    url: &str,
    method: &str,
    timeout: f64,
    retry_on_404: bool,
) -> PyResult<Py<PyAny>> {
    let resp = conv(curation_utils::scraping::get_url_backoffed(
        url,
        method,
        timeout,
        retry_on_404,
    ))?;
    resp_to_dict(py, &resp)
}

#[pyfunction]
#[pyo3(signature = (url, retry_on_404=false))]
pub fn scrape_get_html(
    py: Python<'_>,
    url: &str,
    retry_on_404: bool,
) -> PyResult<(Option<String>, Py<PyAny>)> {
    let (html, resp) = conv(curation_utils::scraping::get_html(url, retry_on_404))?;
    let py_resp = match resp {
        Some(r) => resp_to_dict(py, &r)?,
        None => py.None(),
    };
    Ok((html, py_resp))
}

#[pyfunction]
#[pyo3(signature = (url, timeout=30.0, retry_on_404=false))]
pub fn scrape_get_post_html(url: &str, timeout: f64, retry_on_404: bool) -> PyResult<String> {
    conv(curation_utils::scraping::get_post_html(
        url,
        timeout,
        retry_on_404,
    ))
}

#[pyfunction]
pub fn scrape_select_texts(html: &str, css: &str) -> PyResult<Vec<String>> {
    conv(curation_utils::scraping::select_texts(html, css))
}

#[pyfunction]
pub fn scrape_select_attrs(html: &str, css: &str, attr: &str) -> PyResult<Vec<String>> {
    conv(curation_utils::scraping::select_attrs(html, css, attr))
}

#[pyclass]
pub struct BrowserSessionCore {
    inner: Mutex<curation_utils::scraping::BrowserSession>,
}

#[pymethods]
impl BrowserSessionCore {
    #[staticmethod]
    #[pyo3(signature = (headless=true))]
    fn new_chrome(headless: bool) -> PyResult<Self> {
        let sess = conv(curation_utils::scraping::BrowserSession::new_chrome(headless))?;
        Ok(Self {
            inner: Mutex::new(sess),
        })
    }

    #[staticmethod]
    #[pyo3(signature = (headless=true))]
    fn new_firefox(headless: bool) -> PyResult<Self> {
        let sess = conv(curation_utils::scraping::BrowserSession::new_firefox(
            headless,
        ))?;
        Ok(Self {
            inner: Mutex::new(sess),
        })
    }

    fn get(&self, url: &str) -> PyResult<()> {
        let guard = self.inner.lock().unwrap();
        conv(guard.get(url))
    }

    #[getter]
    fn title(&self) -> PyResult<String> {
        let guard = self.inner.lock().unwrap();
        conv(guard.title())
    }

    #[getter]
    fn page_source(&self) -> PyResult<String> {
        let guard = self.inner.lock().unwrap();
        conv(guard.page_source())
    }

    fn accept_alert(&self) -> PyResult<()> {
        let guard = self.inner.lock().unwrap();
        conv(guard.accept_alert())
    }

    #[pyo3(signature = (script, args=vec![]))]
    fn execute_script(
        &self,
        py: Python<'_>,
        script: &str,
        args: Vec<Bound<'_, PyAny>>,
    ) -> PyResult<Py<PyAny>> {
        let mut json_args = Vec::with_capacity(args.len());
        for a in &args {
            json_args.push(py_to_json(a)?);
        }
        let guard = self.inner.lock().unwrap();
        let ret = conv(guard.execute_script(script, json_args))?;
        json_to_py(py, &ret)
    }

    fn navigate_handling_privacy(&self, url: &str) -> PyResult<()> {
        let guard = self.inner.lock().unwrap();
        conv(guard.navigate_handling_privacy(url))
    }

    #[pyo3(signature = (url=None, scroll_pause=2.0, element_css="body", scroll_btn_css=None, stable_checks=3, timeout=600.0))]
    fn scroll_until_stable(
        &self,
        url: Option<String>,
        scroll_pause: f64,
        element_css: &str,
        scroll_btn_css: Option<String>,
        stable_checks: usize,
        timeout: f64,
    ) -> PyResult<String> {
        let guard = self.inner.lock().unwrap();
        conv(guard.scroll_until_stable(
            url.as_deref(),
            scroll_pause,
            element_css,
            scroll_btn_css.as_deref(),
            stable_checks,
            timeout,
        ))
    }

    fn close(&self) {
        let mut guard = self.inner.lock().unwrap();
        guard.close();
    }
}
