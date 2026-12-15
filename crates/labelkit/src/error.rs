//! The one error type of every labelkit crate, keyed by a closed registry of codes.
//!
//! Each [`ErrorCode`] has a stable spelling, a [`ErrorKind`] that fixes the CLI exit code,
//! and a default recovery hint. Callers branch on the code, never on the message.

use std::fmt;

use serde::Serialize;

/// Result alias used throughout labelkit.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Failure category; each maps to one fixed process exit code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// A bug or an unexpected environment failure.
    Internal,
    /// The command line or call was malformed.
    Usage,
    /// Input, artwork, or local state was invalid; nothing reached a printer.
    Input,
    /// The printer was absent, busy, not ready, or loaded with other media.
    Device,
    /// A print may have happened; the job id stays blocked until resolved.
    Uncertain,
}

impl ErrorKind {
    /// The fixed exit code for this kind: 1 internal, 2 usage, 3 input, 4 device, 5 uncertain.
    pub fn exit_code(self) -> u8 {
        match self {
            Self::Internal => 1,
            Self::Usage => 2,
            Self::Input => 3,
            Self::Device => 4,
            Self::Uncertain => 5,
        }
    }
}

macro_rules! codes {
    ($($variant:ident => $name:literal, $kind:ident, $hint:literal;)+) => {
        /// Stable error codes. Ids are a contract: add freely, never rename.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum ErrorCode {
            $(
                #[doc = concat!("`", $name, "`")]
                $variant,
            )+
        }

        impl ErrorCode {
            /// Every code, in registry order.
            pub const ALL: &'static [ErrorCode] = &[$(Self::$variant),+];

            /// The stable `snake_case` spelling used in JSON and bindings.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }

            /// The category that decides the exit code.
            pub fn kind(self) -> ErrorKind {
                match self {
                    $(Self::$variant => ErrorKind::$kind,)+
                }
            }

            /// The default recovery hint.
            pub fn hint(self) -> &'static str {
                match self {
                    $(Self::$variant => $hint,)+
                }
            }
        }
    };
}

codes! {
    Internal => "internal", Internal, "This is a labelkit bug; report it with the command that failed.";
    Usage => "usage", Usage, "Run labelkit --help or labelkit <command> --help.";
    UnknownModel => "unknown_model", Input, "Run labelkit models for the supported model ids.";
    UnknownMedia => "unknown_media", Input, "Run labelkit models for the media each model supports.";
    MediaRequired => "media_required", Input, "Pass --tape for offline artwork or check that the printer reports loaded media.";
    MediaConflict => "media_conflict", Input, "Omit --tape or render again for the intended media.";
    ModelConflict => "model_conflict", Input, "Omit --model or render again for the intended model.";
    InvalidLength => "invalid_length", Input, "Run labelkit canvas for the supported length range.";
    InvalidImage => "invalid_image", Input, "Use a 1-bit PNG exactly as tall as the print head; images are never resized.";
    InvalidFormat => "invalid_format", Input, "Use a single-frame PNG from labelkit render or text.";
    TransparentImage => "transparent_image", Input, "Flatten the design onto white and preview that opaque PNG.";
    BlankLabel => "blank_label", Input, "Draw something inside the printable band.";
    InkOutsideBand => "ink_outside_band", Input, "Keep ink inside the printable band reported by labelkit canvas.";
    InvalidTemplate => "invalid_template", Input, "Check template syntax, variable names, data, and label geometry.";
    InvalidSvg => "invalid_svg", Input, "Run labelkit canvas for the exact viewBox and band.";
    ExternalResource => "external_resource", Input, "Inline everything; href and url() may only point to #ids in the same SVG.";
    UnsupportedSvg => "unsupported_svg", Input, "Remove scripts, foreign content, and animation.";
    FontRequired => "font_required", Input, "Pass --font with a font file, or convert text to outlines.";
    InvalidFont => "invalid_font", Input, "Pass a readable .ttf, .otf, or .ttc font file.";
    SvgRenderFailed => "svg_render_failed", Input, "Fix the reported SVG problem and render again.";
    EmptyLabel => "empty_label", Input, "Provide text and/or a QR payload.";
    TextTooLarge => "text_too_large", Input, "Shorten the text to at most 2000 characters and 8 lines.";
    TextDoesNotFit => "text_does_not_fit", Input, "Use fewer lines or wider tape.";
    QrTooLarge => "qr_too_large", Input, "Use a short URL or id; the QR payload limit is 2000 bytes.";
    QrDoesNotFit => "qr_does_not_fit", Input, "Shorten the payload or use wider tape.";
    InvalidSequence => "invalid_sequence", Input, "Check page count, model and tape. A chain needs a name and explicit printer serial.";
    ChainConflict => "chain_conflict", Device, "Check the active chain and its last receipt. Finish that chain before starting another job.";
    InvalidJobId => "invalid_job_id", Input, "Use 1-128 ASCII letters, digits, '.', '_', ':' or '-', starting with a letter or digit.";
    JobConflict => "job_conflict", Input, "Reuse the original preview and printer; a new intent needs a new job id.";
    JobNotFound => "job_not_found", Input, "No receipt or history entry has this job id.";
    OutputExists => "output_exists", Input, "Choose a new --output path; previews never overwrite files.";
    InvalidXdgHome => "invalid_xdg_home", Input, "Unset the XDG variable, leave it empty, or make it an absolute path.";
    InvalidDate => "invalid_date", Input, "Use a date such as 2026-03-01.";
    Io => "io_failed", Input, "Check the path and its permissions.";
    State => "state_failed", Input, "Check the labelkit state directory; never delete it to force a retry.";
    BluetoothUnavailable => "bluetooth_unavailable", Device, "Use Linux with a powered Bluetooth adapter and a reachable RFCOMM printer.";
    UsbUnavailable => "usb_unavailable", Device, "Check USB permissions and that the printer is powered on.";
    PrinterSelection => "printer_selection", Device, "Connect exactly one matching printer, or pass --serial. A PT-P700 in P-touch Editor Lite mode does not count: turn Lite off.";
    PrinterLocked => "printer_locked", Device, "Another labelkit process is using the printer; wait for it to finish.";
    InvalidStatus => "invalid_status", Device, "Check the connection and that the printer is in raster mode.";
    StatusTimeout => "status_timeout", Device, "Check the connection and printer power.";
    UsbNotQuiet => "usb_not_quiet", Device, "Wait for the printer and close other P-touch applications.";
    NotReady => "not_ready", Device, "Inspect the printer: it is busy or reports errors.";
    WrongMedia => "wrong_media", Device, "Load the media the preview was rendered for, or render a new preview.";
    ModelMismatch => "model_mismatch", Device, "Render the preview for the connected printer model.";
    JobUncertain => "job_uncertain", Uncertain, "This job may already have printed; inspect the label before choosing a new job id.";
    CompletionUnknown => "completion_unknown", Uncertain, "Inspect the physical label and the job receipt before intentionally retrying.";
    PrinterError => "printer_error", Uncertain, "Inspect the printer and the label; do not retry automatically.";
    ShortWrite => "short_write", Uncertain, "Inspect the physical printer; do not retry automatically.";
}

impl Serialize for ErrorCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A coded, actionable failure: what went wrong and how to recover.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Error {
    /// Stable code from the registry.
    pub code: ErrorCode,
    /// What went wrong, for people.
    pub message: String,
    /// How to recover.
    pub hint: String,
}

impl Error {
    /// An error with the code's default hint.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            hint: code.hint().to_owned(),
        }
    }

    /// Replace the default hint with a more specific one.
    #[must_use]
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }

    /// The failure category.
    pub fn kind(&self) -> ErrorKind {
        self.code.kind()
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn codes_are_unique_snake_case_with_hints() {
        let mut seen = HashSet::new();
        for code in ErrorCode::ALL {
            let name = code.as_str();
            assert!(seen.insert(name), "duplicate code {name}");
            assert!(
                name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
                "{name} is not snake_case"
            );
            assert_ne!(code.hint(), "");
        }
    }

    #[test]
    fn exit_codes_are_fixed_per_kind() {
        assert_eq!(ErrorCode::Usage.kind().exit_code(), 2);
        assert_eq!(ErrorCode::InvalidSvg.kind().exit_code(), 3);
        assert_eq!(ErrorCode::WrongMedia.kind().exit_code(), 4);
        assert_eq!(ErrorCode::JobUncertain.kind().exit_code(), 5);
    }
}
