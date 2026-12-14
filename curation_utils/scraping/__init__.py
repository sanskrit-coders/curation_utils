"""Thin Python shell over the Rust `scraping` core (`curation_utils._core`)."""

from functools import lru_cache

from curation_utils import _core

sleep_approx = _core.scrape_sleep_approx
find_chrome_binary = _core.scrape_find_chrome_binary
get_base_url = _core.scrape_get_base_url
clean_url = _core.scrape_clean_url


class _ResponseProxy:
  def __init__(self, data):
    self.status_code = data["status_code"]
    self.url = data["url"]
    self.text = data["text"]
    self.content = bytes(data["content"])
    self.headers = data["headers"]


def get_selenium_chrome(headless=True, undetected=True):
  return _core.BrowserSessionCore.new_chrome(headless=headless)


def get_selenium_firefox(headless=True):
  return _core.BrowserSessionCore.new_firefox(headless=headless)


def get_selenium_url(url, browser):
  browser.navigate_handling_privacy(url)


def get_url_with_requests_lib(url):
  return _ResponseProxy(_core.scrape_get_url(url, method="GET", timeout=30.0, retry_on_404=False))


def get_url_backoffed(url, method=None, timeout=30.0, retry_on_404=False):
  m = "POST" if method is not None and "post" in str(method).lower() else "GET"
  return _ResponseProxy(_core.scrape_get_url(url, method=m, timeout=timeout, retry_on_404=retry_on_404))


@lru_cache(maxsize=2)
def get_soup(url, config_aws=None, features="html.parser", retry_on_404=False):
  from bs4 import BeautifulSoup
  html, resp_dict = _core.scrape_get_html(url, retry_on_404=retry_on_404)
  resp = _ResponseProxy(resp_dict) if resp_dict is not None else None
  if html is None:
    return (None, resp)
  return (BeautifulSoup(html, features=features), resp)


def get_post_soup(url, timeout=30.0, retry_on_404=False):
  from bs4 import BeautifulSoup
  html = _core.scrape_get_post_html(url, timeout=timeout, retry_on_404=retry_on_404)
  return BeautifulSoup(html, features="html.parser")


def accept_alert(browser):
  browser.accept_alert()


def run_js_safely(script, browser, *args, **kwargs):
  return browser.execute_script(script, list(args))


def scroll_with_selenium(
  url,
  browser,
  scroll_pause=2,
  element_css="body",
  scroll_btn_css=None,
  stable_checks=3,
  timeout=600,
  headless=True,
):
  if browser is None:
    browser = get_selenium_chrome(headless=headless)
  return browser.scroll_until_stable(
    url=url,
    scroll_pause=scroll_pause,
    element_css=element_css,
    scroll_btn_css=scroll_btn_css,
    stable_checks=stable_checks,
    timeout=timeout,
  )


def scroll_and_get_soup(*args, **kwargs):
  from bs4 import BeautifulSoup
  content = scroll_with_selenium(*args, **kwargs)
  if content is None:
    return None
  return BeautifulSoup(content, features="html.parser")
