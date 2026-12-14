//! Transliteration support needed by `file_helper`.
//!
//! Scheme detection, OPTITRANS emission, Tamil reshaping, and
//! transliteration itself live in the `sanscript` crate (the Rust port
//! of indic_transliteration); this module is the curation-specific glue:
//! `get_storage_name`'s scheme-dependent pipeline (mark-off of non-Indic
//! words, `<...>` suspension, dravidian-variant handling) plus a
//! vidyut-lipi fallback for schemes the sanscript crate does not cover
//! (ITRANS/SLP1 and other Indic scripts).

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

/// Port of `indic_transliteration.detect.detect(text) -> str`.
pub fn detect(text: &str) -> &'static str {
  sanscript::detect(text).as_str()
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

fn sanscript_scheme(id: &str, dravidian_source: bool) -> Option<sanscript::Scheme> {
  use sanscript::Scheme as S;
  Some(match id {
    "hk" => {
      if dravidian_source {
        S::HarvardKyotoDravidian
      } else {
        S::HarvardKyoto
      }
    }
    "hk_dravidian" => S::HarvardKyotoDravidian,
    "iast" | "iast_iso_m" => S::Iast,
    "iso" | "iso_vedic" => S::Iso15919,
    "devanagari" => S::Devanagari,
    "optitrans" => S::Optitrans,
    "optitrans_dravidian" => S::OptitransDravidian,
    // Kolkata/Titus are capitalizable IAST relatives without a dedicated
    // sanscript scheme; parse as IAST (approximation).
    "kolkata_v2" | "titus" => S::Iast,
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
  if source_scheme.eq_ignore_ascii_case("tamil") {
    return sanscript::tamil::transliterate_tamil(text, "devanagari")
      .map_err(TransliterationError::UnsupportedScheme);
  }
  if let Some(from) = sanscript_scheme(source_scheme, dravidian_source) {
    return Ok(sanscript::transliterate(text, from, sanscript::Scheme::Devanagari));
  }
  let from = vidyut_scheme(source_scheme)
    .ok_or_else(|| TransliterationError::UnsupportedScheme(source_scheme.to_string()))?;
  let mut lipika = vidyut_lipi::Lipika::new();
  Ok(lipika.transliterate(text, from, vidyut_lipi::Scheme::Devanagari))
}

/// Emit Devanagari text as OPTITRANS (delegates to the sanscript crate).
pub fn devanagari_to_optitrans(text: &str, dravidian: bool) -> String {
  sanscript::devanagari_to_optitrans(text, dravidian)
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
    if let Some(from) = sanscript_scheme(&effective_source, dravidian_source) {
      let to = if dravidian_target {
        sanscript::Scheme::OptitransDravidian
      } else {
        sanscript::Scheme::Optitrans
      };
      return Ok(sanscript::transliterate(segment, from, to));
    }
    let deva = to_devanagari(segment, &effective_source, dravidian_source)?;
    Ok(sanscript::devanagari_to_optitrans(&deva, dravidian_target))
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

/// Tamil -> Devanagari via `sanscript::tamil::transliterate_tamil`.
pub fn transliterate_tamil_to_devanagari(text: &str) -> Result<String, TransliterationError> {
  sanscript::tamil::transliterate_tamil(text, "devanagari")
    .map_err(TransliterationError::UnsupportedScheme)
}
