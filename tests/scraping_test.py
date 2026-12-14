from curation_utils import _core, scraping


def test_url_helpers_and_chrome_discovery():
  assert scraping.get_base_url("https://example.com/a/b?x=1") == "https://example.com"
  assert scraping.get_base_url("https://example.com/a/b", with_trailing_slash=True) == "https://example.com/"
  assert scraping.clean_url("https://example.com/a#frag") == "https://example.com/a"
  # find_chrome_binary returns a string path or None cleanly without selenium.
  bin_path = scraping.find_chrome_binary()
  assert bin_path is None or isinstance(bin_path, str)


def test_get_soup_reads_local_file_via_rust(tmp_path):
  html_file = tmp_path / "sample.html"
  html_file.write_text("<html><body><p class='hi'>नमस्ते</p></body></html>", encoding="utf-8")
  soup, resp = scraping.get_soup(f"file://{html_file}")
  assert resp is None
  assert soup is not None
  assert soup.select_one("p.hi").text == "नमस्ते"


def test_rust_scraper_selectors_and_browser_session_type():
  assert _core.scrape_select_texts("<div><span>one</span><span>two</span></div>", "span") == ["one", "two"]
  assert _core.scrape_select_attrs("<a href='/x'>x</a>", "a", "href") == ["/x"]
  assert hasattr(_core, "BrowserSessionCore")
