//! A rendered label with what it was made from, and its preview PNG file.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use labelkit::{Error, ErrorCode, Label, Result};
use serde::Serialize;

use crate::png;

/// What a label was rendered from, kept so history can find and reproduce it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Source {
    /// Searchable text: the `text` input, or the `<text>` content of the SVG, one element
    /// per line.
    pub text: String,
    /// QR payload, if any.
    pub qr: Option<String>,
    /// The original SVG source when rendered from SVG.
    pub svg: Option<String>,
    /// Family names of the fonts made available to the renderer.
    pub fonts: Vec<String>,
}

/// A validated label and its source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    /// The exact pixels, validated for a model and medium.
    pub label: Label,
    /// What the pixels were rendered from.
    pub source: Source,
}

impl Preview {
    /// The preview PNG: 1-bit grayscale (0 = black = ink) at the model's dpi, with
    /// `labelkit:model`, `labelkit:media`, `labelkit:text`, `labelkit:qr` (if any),
    /// `labelkit:svg` (compressed, if any), and `labelkit:fonts` (JSON array) text chunks.
    pub fn to_png(&self) -> Vec<u8> {
        #[expect(
            clippy::expect_used,
            reason = "encoding a validated, non-empty label into memory with constant keywords cannot fail"
        )]
        png::encode(self).expect("PNG encoding into memory")
    }

    /// Load a preview PNG exactly as saved; pixels are never resized or dithered.
    ///
    /// `model` and `media` must agree with `labelkit:model` and `labelkit:media` when
    /// both are present. Without either, the model is the default model, and media is
    /// required. Only single-frame, opaque, 1-bit grayscale PNGs at head height are
    /// accepted; the header is checked before any pixel data is decoded.
    pub fn from_png(bytes: &[u8], model: Option<&str>, media: Option<&str>) -> Result<Preview> {
        png::decode(bytes, model, media)
    }

    /// Write the preview PNG to a new file and return its absolute path.
    ///
    /// With `output`, the file must not exist yet. Without, a collision-free
    /// `preview-*.png` is created in `$XDG_CACHE_HOME/labelkit/previews` (default
    /// `~/.cache`). Existing files are never overwritten.
    pub fn save(&self, output: Option<&Path>) -> Result<PathBuf> {
        save_bytes(&self.to_png(), output)
    }
}

pub(crate) fn save_bytes(bytes: &[u8], output: Option<&Path>) -> Result<PathBuf> {
    let path = if let Some(path) = output {
        write_new(path, bytes)?
    } else {
        let directory = previews_dir(std::env::var_os("XDG_CACHE_HOME"), std::env::home_dir())?;
        write_in(&directory, bytes)?
    };
    fs::canonicalize(&path).map_err(|error| io_error(&path, &error))
}

fn previews_dir(xdg_cache: Option<OsString>, home: Option<PathBuf>) -> Result<PathBuf> {
    let cache = match xdg_cache.filter(|value| !value.is_empty()) {
        Some(value) => {
            let path = PathBuf::from(value);
            if !path.is_absolute() {
                return Err(Error::new(
                    ErrorCode::InvalidXdgHome,
                    format!("XDG_CACHE_HOME={} is not an absolute path.", path.display()),
                ));
            }
            path
        }
        None => home
            .ok_or_else(|| Error::new(ErrorCode::Io, "Cannot find the home directory."))?
            .join(".cache"),
    };
    Ok(cache.join("labelkit").join("previews"))
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<PathBuf> {
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                Error::new(
                    ErrorCode::OutputExists,
                    format!("{} already exists.", path.display()),
                )
            } else {
                io_error(path, &error)
            }
        })?;
    fill(file, path, bytes)?;
    Ok(path.to_owned())
}

fn write_in(directory: &Path, bytes: &[u8]) -> Result<PathBuf> {
    fs::create_dir_all(directory).map_err(|error| io_error(directory, &error))?;
    let (file, path) = tempfile::Builder::new()
        .prefix("preview-")
        .suffix(".png")
        .tempfile_in(directory)
        .and_then(|file| file.keep().map_err(|error| error.error))
        .map_err(|error| io_error(directory, &error))?;
    fill(file, &path, bytes)?;
    Ok(path)
}

/// Write all bytes, removing the new file if that fails.
fn fill(mut file: File, path: &Path, bytes: &[u8]) -> Result<()> {
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| {
            let _ = fs::remove_file(path);
            io_error(path, &error)
        })
}

fn io_error(path: &Path, error: &io::Error) -> Error {
    Error::new(ErrorCode::Io, format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_dir_follows_xdg_rules() {
        let home = Some(PathBuf::from("/home/u"));
        let dir = |xdg: Option<&str>| previews_dir(xdg.map(OsString::from), home.clone());
        assert_eq!(
            dir(None).unwrap(),
            PathBuf::from("/home/u/.cache/labelkit/previews")
        );
        assert_eq!(
            dir(Some("")).unwrap(),
            PathBuf::from("/home/u/.cache/labelkit/previews")
        );
        assert_eq!(
            dir(Some("/c")).unwrap(),
            PathBuf::from("/c/labelkit/previews")
        );
        assert_eq!(
            dir(Some("rel")).unwrap_err().code,
            ErrorCode::InvalidXdgHome
        );
    }

    #[test]
    fn writes_never_overwrite_and_names_never_collide() {
        let dir = tempfile::tempdir().unwrap();
        let first = write_in(dir.path(), b"a").unwrap();
        let second = write_in(dir.path(), b"b").unwrap();
        assert_ne!(first, second);
        let name = first.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.starts_with("preview-") && first.extension() == Some("png".as_ref()),
            "{name}"
        );
        assert_eq!(
            write_new(&first, b"c").unwrap_err().code,
            ErrorCode::OutputExists
        );
        assert_eq!(fs::read(&first).unwrap(), b"a");
    }
}
