//! Transliteration support needed by `file_helper`:
//!
//! - [`detect`] — faithful port of `indic_transliteration.detect`.
//! - OPTITRANS emission from Devanagari (generated tables in
//!   `optitrans_tables`), used to build storage names.
//! - Source -> Devanagari parsing via the `sanscript` crate (HK,
//!   HK-Dravidian, ISO 15919, IAST, Devanagari — byte-compatible with the
//!   Python package), falling back to `vidyut-lipi` for other schemes
//!   (ITRANS, SLP1, Velthuis, WX, Tamil and other Indic scripts).
//! - `mark_off_non_indic_in_line` (port of the Python scheme method).

pub mod optitrans_tables;

use std::sync::OnceLock;

use regex::Regex;

use optitrans_tables as t;

/// Error type for transliteration failures.
#[derive(Debug, thiserror::Error)]
pub enum TransliterationError {
  #[error("unsupported source scheme: {0}")]
  UnsupportedScheme(String),
}

/// Roman scheme ids recognized by the Python `roman` module
/// (`roman.ALL_SCHEME_IDS`).
pub const ALL_ROMAN_SCHEME_IDS: &[&str] = &[
  "baraha",
  "cyrillic",
  "hk",
  "hk_dravidian",
  "iast",
  "iast_iso_m",
  "iso",
  "iso_vedic",
  "itrans",
  "itrans_lowercase",
  "kolkata_v2",
  "mahajani",
  "multani",
  "optitrans",
  "persian_old",
  "slp1_accented",
  "titus",
  "velthuis",
  "wx",
  "baraha_skt",
  "slp1",
  "itrans_dravidian",
  "optitrans_dravidian",
  "avestan",
];

/// Roman scheme ids whose tokens are capitalized
/// (`roman.CAPITALIZABLE_SCHEME_IDS`).
pub const CAPITALIZABLE_SCHEME_IDS: &[&str] = &["iast", "iast_iso_m", "iso", "iso_vedic", "kolkata_v2", "titus"];

fn iast_or_kolkata_only() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"[āīūṛṝḷḹēōṃḥṅñṭḍṇśṣḻĀĪŪṚṜḶḸĒŌṂḤṄÑṬḌṆŚṢḺ]").unwrap())
}

fn kolkata_only() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"[ēō]").unwrap())
}

fn itrans_only() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"ee|oo|\^[iI]|RR[iI]|L[iI]|~N|N\^|Ch|chh|JN|sh|Sh|\.a").unwrap())
}

fn slp1_only() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| {
    Regex::new(r"[fFxXEOCYwWqQPB]|kz|Nk|Ng|tT|dD|Sc|Sn|[aAiIuUfFxXeEoO]R|G[yr]|(^|\W)G").unwrap()
  })
}

fn velthuis_only() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r#"\.[mhnrltds]|"n|~s"#).unwrap())
}

fn itrans_or_velthuis_only() -> &'static Regex {
  static RE: OnceLock<Regex> = OnceLock::new();
  RE.get_or_init(|| Regex::new(r"aa|ii|uu|~n").unwrap())
}

/// Brahmic blocks considered by `indic_transliteration.detect`, sorted by
/// descending block start (as in the Python `BLOCKS`).
const BRAHMIC_BLOCKS: &[(&str, u32)] = &[
  ("malayalam", 0x0d00),
  ("kannada", 0x0c80),
  ("telugu", 0x0c00),
  ("tamil", 0x0b80),
  ("oriya", 0x0b00),
  ("gujarati", 0x0a80),
  ("gurmukhi", 0x0a00),
  ("bengali", 0x0980),
  ("devanagari", 0x0900),
];

const BRAHMIC_FIRST: u32 = 0x0900;
const BRAHMIC_LAST: u32 = 0x0d7f;

/// Port of `indic_transliteration.detect.detect(text) -> str`.
pub fn detect(text: &str) -> &'static str {
  for ch in text.chars() {
    let code = ch as u32;
    if code >= BRAHMIC_FIRST {
      for (name, start) in BRAHMIC_BLOCKS {
        if *start <= code && code <= BRAHMIC_LAST {
          return name;
        }
      }
    }
  }
  if iast_or_kolkata_only().is_match(text) {
    if kolkata_only().is_match(text) {
      return "kolkata_v2";
    } else {
      return "iast";
    }
  }
  if itrans_only().is_match(text) {
    return "itrans";
  }
  if slp1_only().is_match(text) {
    return "slp1";
  }
  if velthuis_only().is_match(text) {
    return "velthuis";
  }
  if itrans_or_velthuis_only().is_match(text) {
    return "itrans";
  }
  "hk"
}

/// Port of the scheme method `mark_off_non_indic_in_line`: wrap every
/// whitespace-delimited word whose detected scheme differs from
/// `scheme_name` (case-insensitive) in `<...>`.
pub fn mark_off_non_indic_in_line(text: &str, scheme_name: &str) -> String {
  let scheme_lower = scheme_name.to_lowercase();
  text
    .split_whitespace()
    .map(|word| {
      if detect(word).to_lowercase() != scheme_lower {
        format!("<{word}>")
      } else {
        word.to_string()
      }
    })
    .collect::<Vec<_>>()
    .join(" ")
}

fn vidyut_scheme(scheme_id: &str) -> Option<vidyut_lipi::Scheme> {
  use vidyut_lipi::Scheme as S;
  Some(match scheme_id {
    "assamese" => S::Assamese,
    "bengali" => S::Bengali,
    "brahmi" => S::Brahmi,
    "devanagari" => S::Devanagari,
    "gujarati" => S::Gujarati,
    "gurmukhi" => S::Gurmukhi,
    "kannada" => S::Kannada,
    "malayalam" => S::Malayalam,
    "oriya" => S::Odia,
    "tamil" => S::Tamil,
    "telugu" => S::Telugu,
    "itrans" | "itrans_lowercase" => S::Itrans,
    "slp1" | "slp1_accented" => S::Slp1,
    "velthuis" => S::Velthuis,
    "wx" => S::Wx,
    "baraha" | "baraha_skt" => S::BarahaSouth,
    "grantha" => S::Grantha,
    _ => return None,
  })
}

/// Transliterate `text` from `source_scheme` (a Python sanscript scheme id)
/// to Devanagari.
fn to_devanagari(
  text: &str,
  source_scheme: &str,
  dravidian_source: bool,
) -> Result<String, TransliterationError> {
  use sanscript::Scheme as SS;
  let via_vidyut = |text: &str, id: &str| -> Result<String, TransliterationError> {
    let from = vidyut_scheme(id).ok_or_else(|| TransliterationError::UnsupportedScheme(id.to_string()))?;
    let mut lipika = vidyut_lipi::Lipika::new();
    Ok(lipika.transliterate(text, from, vidyut_lipi::Scheme::Devanagari))
  };
  Ok(match source_scheme {
    "devanagari" => text.to_string(),
    "hk" => {
      if dravidian_source {
        sanscript::transliterate(text, SS::HarvardKyotoDravidian, SS::Devanagari)
      } else {
        sanscript::transliterate(text, SS::HarvardKyoto, SS::Devanagari)
      }
    }
    "hk_dravidian" => sanscript::transliterate(text, SS::HarvardKyotoDravidian, SS::Devanagari),
    "iast" | "iast_iso_m" => sanscript::transliterate(text, SS::Iast, SS::Devanagari),
    "iso" | "iso_vedic" => sanscript::transliterate(text, SS::Iso15919, SS::Devanagari),
    // Kolkata/Titus are capitalizable IAST relatives without a dedicated
    // sanscript.rust scheme; parse as IAST (approximation, as in Python
    // the token sets differ only in capitalization conventions).
    "kolkata_v2" | "titus" => sanscript::transliterate(text, SS::Iast, SS::Devanagari),
    // OPTITRANS has no vidyut scheme; its tokens largely coincide with HK.
    "optitrans" | "optitrans_dravidian" => {
      sanscript::transliterate(text, SS::HarvardKyotoDravidian, SS::Devanagari)
    }
    other => via_vidyut(text, other)?,
  })
}

struct OptitransTables {
  consonants: &'static [(&'static str, &'static str)],
  extra_consonants: &'static [(&'static str, &'static str)],
  vowels: &'static [(&'static str, &'static str)],
  vowel_marks: &'static [(&'static str, &'static str)],
  yogavaahas: &'static [(&'static str, &'static str)],
  symbols: &'static [(&'static str, &'static str)],
  accents: &'static [(&'static str, &'static str)],
  virama: &'static str,
  shortcuts: &'static [(&'static str, &'static str)],
}

fn optitrans_tables(dravidian: bool) -> OptitransTables {
  if dravidian {
    OptitransTables {
      consonants: t::OPTITRANS_DRAVIDIAN_CONSONANTS,
      extra_consonants: t::OPTITRANS_DRAVIDIAN_EXTRA_CONSONANTS,
      vowels: t::OPTITRANS_DRAVIDIAN_VOWELS,
      vowel_marks: t::OPTITRANS_DRAVIDIAN_VOWEL_MARKS,
      yogavaahas: t::OPTITRANS_DRAVIDIAN_YOGAVAAHAS,
      symbols: t::OPTITRANS_DRAVIDIAN_SYMBOLS,
      accents: t::OPTITRANS_DRAVIDIAN_ACCENTS,
      virama: t::OPTITRANS_DRAVIDIAN_VIRAMA,
      shortcuts: t::OPTITRANS_DRAVIDIAN_SHORTCUTS,
    }
  } else {
    OptitransTables {
      consonants: t::OPTITRANS_CONSONANTS,
      extra_consonants: t::OPTITRANS_EXTRA_CONSONANTS,
      vowels: t::OPTITRANS_VOWELS,
      vowel_marks: t::OPTITRANS_VOWEL_MARKS,
      yogavaahas: t::OPTITRANS_YOGAVAAHAS,
      symbols: t::OPTITRANS_SYMBOLS,
      accents: t::OPTITRANS_ACCENTS,
      virama: t::OPTITRANS_VIRAMA,
      shortcuts: t::OPTITRANS_SHORTCUTS,
    }
  }
}

/// Longest table key matching at `chars[i..]`; returns (key_char_len, token).
fn longest_match<'a>(chars: &[char], i: usize, table: &'a [(&'static str, &'static str)]) -> Option<(usize, &'a str)> {
  let mut best: Option<(usize, &'static str)> = None;
  for (key, token) in table {
    let klen = key.chars().count();
    if i + klen <= chars.len() && chars[i..i + klen].iter().zip(key.chars()).all(|(a, b)| *a == b) {
      if best.map(|(bl, _)| klen > bl).unwrap_or(true) {
        best = Some((klen, token));
      }
    }
  }
  best
}

/// Emit Devanagari text as OPTITRANS (or its Dravidian variant), mirroring
/// indic_transliteration's brahmic->roman mapper: a consonant carries an
/// inherent `a` that is dropped before a virama or replaced by a vowel
/// mark; dependent vowel marks, yogavāhas, symbols and accents flush the
/// inherent vowel first.
pub fn devanagari_to_optitrans(text: &str, dravidian: bool) -> String {
  let tables = optitrans_tables(dravidian);
  let chars: Vec<char> = text.chars().collect();
  let virama_chars: Vec<char> = tables.virama.chars().collect();
  let mut out = String::new();
  let mut pending_inherent = false;
  let flush = |out: &mut String, pending: &mut bool| {
    if *pending {
      out.push('a');
      *pending = false;
    }
  };
  let mut i = 0;
  while i < chars.len() {
    // Virama (single char in both tables).
    if chars[i..].starts_with(&virama_chars) {
      pending_inherent = false;
      i += virama_chars.len();
      continue;
    }
    if let Some((klen, token)) = longest_match(&chars, i, tables.consonants) {
      // A following consonant (with no virama between) means the previous
      // consonant carried its inherent `a`.
      flush(&mut out, &mut pending_inherent);
      out.push_str(token);
      pending_inherent = true;
      i += klen;
      continue;
    }
    if let Some((klen, token)) = longest_match(&chars, i, tables.extra_consonants) {
      flush(&mut out, &mut pending_inherent);
      out.push_str(token);
      pending_inherent = true;
      i += klen;
      continue;
    }
    if let Some((klen, token)) = longest_match(&chars, i, tables.vowel_marks) {
      // A dependent vowel mark replaces the inherent `a` — no flush.
      pending_inherent = false;
      out.push_str(token);
      i += klen;
      continue;
    }
    if let Some((klen, token)) = longest_match(&chars, i, tables.vowels) {
      flush(&mut out, &mut pending_inherent);
      out.push_str(token);
      i += klen;
      continue;
    }
    if let Some((klen, token)) = longest_match(&chars, i, tables.yogavaahas) {
      flush(&mut out, &mut pending_inherent);
      out.push_str(token);
      i += klen;
      continue;
    }
    if let Some((klen, token)) = longest_match(&chars, i, tables.symbols) {
      flush(&mut out, &mut pending_inherent);
      out.push_str(token);
      i += klen;
      continue;
    }
    if let Some((klen, token)) = longest_match(&chars, i, tables.accents) {
      flush(&mut out, &mut pending_inherent);
      out.push_str(token);
      i += klen;
      continue;
    }
    flush(&mut out, &mut pending_inherent);
    // Python SchemeMap pass-through: a canonical token with no OPTITRANS
    // mapping is emitted unchanged. The main case reaching here is U+A8F3
    // DEVANAGARI SIGN ..., produced by sanscript.rust when parsing IAST
    // `ṁ` (U+1E41, an alternate of `m̐`); Python emits the original `ṁ`.
    if chars[i] == '\u{a8f3}' {
      out.push('\u{1e41}');
      i += 1;
      continue;
    }
    out.push(chars[i]);
    i += 1;
  }
  flush(&mut out, &mut pending_inherent);
  for (from, to) in tables.shortcuts {
    if out.contains(from) {
      out = out.replace(from, to);
    }
  }
  out
}

/// Port of `sanscript.transliterate(text, source, OPTITRANS, ...)` for the
/// `get_storage_name` call sites: handles `maybe_use_dravidian_variant`
/// scheme switching and optional `<...>` suspension (text inside angle
/// brackets passes through untouched).
pub fn transliterate_to_optitrans(
  text: &str,
  source_scheme: &str,
  maybe_use_dravidian_variant: &str,
  suspend_on_angle: bool,
) -> Result<String, TransliterationError> {
  let mut effective_source = source_scheme.to_string();
  let mut dravidian_target = false;
  let mut dravidian_source = false;
  if maybe_use_dravidian_variant == "yes" {
    if ["kannada", "tamil", "telugu", "malayalam"].contains(&source_scheme) {
      dravidian_target = true;
    } else if ["optitrans", "itrans", "hk"].contains(&source_scheme) {
      effective_source = format!("{source_scheme}_dravidian");
      dravidian_source = true;
    }
  } else if maybe_use_dravidian_variant == "force" {
    dravidian_target = true;
  }
  if source_scheme == "hk_dravidian" {
    dravidian_source = true;
  }

  let convert_segment = |segment: &str| -> Result<String, TransliterationError> {
    let deva = to_devanagari(segment, &effective_source, dravidian_source)?;
    Ok(devanagari_to_optitrans(&deva, dravidian_target))
  };

  if !suspend_on_angle {
    return convert_segment(text);
  }
  // Split on <...> spans, converting only the outside segments.
  let mut result = String::new();
  let mut rest = text;
  while let Some(start) = rest.find('<') {
    if start > 0 {
      result.push_str(&convert_segment(&rest[..start])?);
    }
    rest = &rest[start..];
    match rest.find('>') {
      Some(end) => {
        result.push_str(&rest[..=end]);
        rest = &rest[end + 1..];
      }
      None => {
        result.push_str(rest);
        rest = "";
        break;
      }
    }
  }
  if !rest.is_empty() {
    result.push_str(&convert_segment(rest)?);
  }
  Ok(result)
}

/// Tamil -> Devanagari. The Python implementation uses
/// `aksharamukha_helper.transliterate_tamil`; here we use vidyut-lipi's
/// Tamil scheme (approximate — aksharamukha has Tamil-specific reshaping).
pub fn transliterate_tamil_to_devanagari(text: &str) -> Result<String, TransliterationError> {
  to_devanagari(text, "tamil", false)
}
