//! The explicit font set: the only fonts the renderer can ever see.

use std::fmt::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use labelkit::{Error, ErrorCode, Result};
use resvg::usvg::{FontResolver, FontdbResolver, fontdb};
use serde::Serialize;
use sha2::{Digest as _, Sha256};
use skrifa::instance::{LocationRef, Size};
use skrifa::string::StringId;
use skrifa::{FontRef, MetadataProvider as _};

const MAX_FONT_FILES: usize = 16;
const BUNDLED: &[u8] = include_bytes!("../fonts/RobotoMono.ttf");
const BUNDLED_FAMILY: &str = "Roboto Mono";
const BUNDLED_STYLE: &str = "Regular";

/// An explicit set of font files. Nothing else is ever loaded: no system fonts.
///
/// The first font's family is the default family and every generic family (`serif`,
/// `sans-serif`, `monospace`, `cursive`, `fantasy`), so unmatched text falls back to it
/// instead of vanishing.
pub struct Fonts {
    info: Vec<FontInfo>,
    primary: Option<Arc<Vec<u8>>>,
    resolver: FontdbResolver,
}

/// A font made available to the renderer; not proof that any glyph used it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FontInfo {
    /// Absolute path of the font file, or `None` for the bundled font.
    pub path: Option<String>,
    /// Lowercase hex SHA-256 of the font file.
    pub sha256: String,
    /// Family name, as text selects it with `font-family`.
    pub family: String,
    /// Style (subfamily) name, such as `Regular` or `Bold Italic`.
    pub style: String,
}

/// Vertical metrics of the default font at one pixel size.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LineMetrics {
    /// Pixels above the baseline.
    pub ascent: f32,
    /// Pixels below the baseline, positive.
    pub descent: f32,
}

struct Loaded {
    info: FontInfo,
    data: Arc<Vec<u8>>,
}

impl Fonts {
    /// Load and fingerprint font files, keeping their order; at most 16.
    pub fn load(paths: &[PathBuf]) -> Result<Fonts> {
        if paths.len() > MAX_FONT_FILES {
            return Err(Error::new(
                ErrorCode::InvalidFont,
                format!("At most {MAX_FONT_FILES} font files; got {}.", paths.len()),
            )
            .with_hint("Pass only the fonts the artwork uses."));
        }
        let loaded = paths
            .iter()
            .map(|path| load_file(path))
            .collect::<Result<Vec<_>>>()?;
        Ok(assemble(loaded))
    }

    /// The bundled Roboto Mono (SIL Open Font License).
    pub fn bundled() -> Fonts {
        assemble(vec![Loaded {
            info: FontInfo {
                path: None,
                sha256: sha256_hex(BUNDLED),
                family: BUNDLED_FAMILY.to_owned(),
                style: BUNDLED_STYLE.to_owned(),
            },
            data: Arc::new(BUNDLED.to_vec()),
        }])
    }

    /// The fonts in load order.
    pub fn info(&self) -> &[FontInfo] {
        &self.info
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.info.is_empty()
    }

    /// Distinct family names in load order.
    pub(crate) fn families(&self) -> Vec<String> {
        let mut families: Vec<String> = Vec::new();
        for info in &self.info {
            if !families.contains(&info.family) {
                families.push(info.family.clone());
            }
        }
        families
    }

    pub(crate) fn default_family(&self) -> Option<&str> {
        self.info.first().map(|info| info.family.as_str())
    }

    pub(crate) fn resolver(&self) -> &dyn FontResolver {
        &self.resolver
    }

    /// Ascent and descent of the default font at `pixels` per em.
    pub(crate) fn line_metrics(&self, pixels: f32) -> Option<LineMetrics> {
        let data = self.primary.as_ref()?;
        let font = FontRef::from_index(data, 0).ok()?;
        let metrics = font.metrics(Size::new(pixels), LocationRef::default());
        Some(LineMetrics {
            ascent: metrics.ascent,
            descent: -metrics.descent,
        })
    }
}

impl fmt::Debug for Fonts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fonts")
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

fn load_file(path: &Path) -> Result<Loaded> {
    let invalid = |reason: String| {
        Error::new(
            ErrorCode::InvalidFont,
            format!("Cannot load font file {}: {reason}", path.display()),
        )
    };
    let data = std::fs::read(path).map_err(|error| invalid(error.to_string()))?;
    let (family, style) = describe(&data).ok_or_else(|| invalid("not a font".into()))?;
    let absolute = std::fs::canonicalize(path).map_err(|error| invalid(error.to_string()))?;
    Ok(Loaded {
        info: FontInfo {
            path: Some(absolute.display().to_string()),
            sha256: sha256_hex(&data),
            family,
            style,
        },
        data: Arc::new(data),
    })
}

/// Family (as the renderer matches it) and style of the first face, or `None`.
fn describe(data: &[u8]) -> Option<(String, String)> {
    let mut db = fontdb::Database::new();
    let ids = db.load_font_source(fontdb::Source::Binary(Arc::new(data.to_vec())));
    let face = db.face(*ids.first()?)?;
    let family = face
        .families
        .iter()
        .find(|(_, language)| *language == fontdb::Language::English_UnitedStates)
        .or_else(|| face.families.first())?
        .0
        .clone();
    let font = FontRef::from_index(data, face.index).ok()?;
    let style = [
        StringId::TYPOGRAPHIC_SUBFAMILY_NAME,
        StringId::SUBFAMILY_NAME,
    ]
    .into_iter()
    .find_map(|id| font.localized_strings(id).english_or_first())
    .map_or_default(|name| name.to_string());
    Some((family, style))
}

fn assemble(loaded: Vec<Loaded>) -> Fonts {
    let mut db = fontdb::Database::new();
    for font in &loaded {
        db.load_font_source(fontdb::Source::Binary(font.data.clone()));
    }
    if let Some(first) = loaded.first() {
        let family = &first.info.family;
        db.set_serif_family(family);
        db.set_sans_serif_family(family);
        db.set_monospace_family(family);
        db.set_cursive_family(family);
        db.set_fantasy_family(family);
    }
    Fonts {
        primary: loaded.first().map(|font| font.data.clone()),
        info: loaded.into_iter().map(|font| font.info).collect(),
        resolver: FontdbResolver::new(move || db),
    }
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_constants_match_the_font_file() {
        let (family, style) = describe(BUNDLED).unwrap();
        assert_eq!(
            (family.as_str(), style.as_str()),
            (BUNDLED_FAMILY, BUNDLED_STYLE)
        );
        let metrics = Fonts::bundled().line_metrics(40.0).unwrap();
        assert!(
            metrics.ascent > 20.0 && metrics.descent > 5.0,
            "{metrics:?}"
        );
    }

    #[test]
    fn rejects_non_fonts_and_too_many_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("not-a-font.ttf");
        std::fs::write(&path, b"hello").unwrap();
        let code = |paths: &[PathBuf]| Fonts::load(paths).unwrap_err().code;
        assert_eq!(code(&[path]), ErrorCode::InvalidFont);
        assert_eq!(
            code(&[dir.path().join("missing.ttf")]),
            ErrorCode::InvalidFont
        );
        assert_eq!(code(&vec![PathBuf::from("x"); 17]), ErrorCode::InvalidFont);
    }

    #[test]
    fn loads_files_with_absolute_paths_and_digests() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mono.ttf");
        std::fs::write(&path, BUNDLED).unwrap();
        let fonts = Fonts::load(&[path]).unwrap();
        let info = &fonts.info()[0];
        assert!(Path::new(info.path.as_deref().unwrap()).is_absolute());
        assert_eq!(info.sha256, Fonts::bundled().info()[0].sha256);
        assert_eq!(fonts.families(), vec![BUNDLED_FAMILY.to_owned()]);
    }
}
