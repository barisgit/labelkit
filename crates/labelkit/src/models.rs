//! The registry of supported printer models.
//!
//! A new model in a known protocol family is one entry in [`all`]. A new family adds a
//! [`Family`] variant and a [`crate::Driver`] implementation; callers stay unchanged because
//! status, media, and capabilities flow through the same types.

use serde::Serialize;

use crate::{Driver, Error, ErrorCode, PtouchRaster, Result};

/// A printer model: identity, geometry, supported media, and protocol features.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Model {
    /// Stable id used on the command line and in stored receipts, such as `pt-p700`.
    pub id: &'static str,
    /// Human name.
    pub name: &'static str,
    /// Protocol family; selects the driver.
    pub family: Family,
    /// USB vendor and product id used for discovery.
    pub usb: UsbId,
    /// Physical print verification, keyed by supported transport.
    pub transports: Transports,
    /// Bluetooth Classic serial service channel, if available.
    pub rfcomm_channel: Option<u8>,
    /// Expected status model byte, when known.
    pub status_code: Option<u8>,
    /// Print head pins: every raster for this model is exactly this many rows high.
    pub head_pins: u16,
    /// Resolution along and across the medium, in dots per inch.
    pub dpi: u16,
    /// Longest raster the model accepts, in columns (dots along the medium).
    pub max_columns: u32,
    /// Media the model supports, in registry order.
    pub media: &'static [Media],
    /// Protocol features the driver enables for this model.
    pub features: Features,
}

/// Physical print evidence, independent of discovery or status success.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verification {
    /// Implemented without a confirmed print.
    Untested,
    /// A human confirmed physical output.
    Tested,
    /// Known not to work.
    Broken,
}

/// Verification for each supported transport. Unsupported keys are omitted.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Transports {
    /// USB raster interface.
    pub usb: Verification,
    /// Bluetooth Classic serial interface.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bluetooth: Option<Verification>,
}

/// USB identity of a model.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct UsbId {
    /// USB vendor id.
    pub vendor: u16,
    /// USB product id in printer (raster) mode.
    pub product: u16,
}

/// A medium a model can print on, with its printable band on the head.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Media {
    /// Stable id used with `--tape`, such as `12`.
    pub id: &'static str,
    /// Human name.
    pub name: &'static str,
    /// Width code the printer reports in its status when this medium is loaded.
    pub status_width: u8,
    /// Rows of the head that may carry ink on this medium.
    pub band: Band,
}

/// A contiguous range of head rows: `top..top + height`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Band {
    /// First printable row.
    pub top: u16,
    /// Number of printable rows.
    pub height: u16,
}

/// Initialization and compression command ordering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageSetup {
    /// Select compression before switching modes, as on the PT-P700.
    Legacy,
    /// Send page dimensions and status control before selecting compression.
    Explicit,
}

/// Protocol features a driver enables per model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Features {
    /// Raster lines are sent PackBits-framed after selecting compression mode.
    pub packbits: bool,
    /// The model needs an explicit switch to raster command mode (`ESC i a 1`).
    pub raster_mode_switch: bool,
    /// Send explicit page information, margins and automatic status control.
    pub page_setup: PageSetup,
    /// The model cuts automatically when `ESC i M` sets the auto-cut bit.
    pub auto_cut: bool,
}

/// A protocol family. Each family has exactly one driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Family {
    /// Brother P-touch raster protocol (PT-P700 and relatives).
    PtouchRaster,
}

impl Family {
    /// The driver that speaks this family's protocol.
    pub fn driver(self) -> &'static dyn Driver {
        match self {
            Self::PtouchRaster => &PtouchRaster,
        }
    }
}

const fn centred(head_pins: u16, height: u16) -> Band {
    Band {
        top: (head_pins - height) / 2,
        height,
    }
}

const fn tape(id: &'static str, name: &'static str, status_width: u8, dots: u16) -> Media {
    Media {
        id,
        name,
        status_width,
        band: centred(128, dots),
    }
}

/// Printable dots per tape on 128-pin P-touch heads, as confirmed by the PT-P700 helper.
const PTOUCH_128_TAPES: &[Media] = &[
    tape("3.5", "3.5 mm tape", 4, 24),
    tape("6", "6 mm tape", 6, 32),
    tape("9", "9 mm tape", 9, 52),
    tape("12", "12 mm tape", 12, 76),
    tape("18", "18 mm tape", 18, 120),
    tape("24", "24 mm tape", 24, 128),
];

const MODELS: &[Model] = &[
    Model {
        id: "pt-p700",
        transports: Transports {
            usb: Verification::Tested,
            bluetooth: None,
        },
        rfcomm_channel: None,
        status_code: None,
        name: "Brother PT-P700",
        family: Family::PtouchRaster,
        usb: UsbId {
            vendor: 0x04f9,
            product: 0x2061,
        },
        head_pins: 128,
        dpi: 180,
        max_columns: 2000,
        media: PTOUCH_128_TAPES,
        features: Features {
            page_setup: PageSetup::Legacy,
            packbits: true,
            raster_mode_switch: true,
            auto_cut: true,
        },
    },
    Model {
        // Brother Raster Command Reference v1.02, §§ 2–4 and Appendix A.
        id: "pt-p710bt",
        name: "Brother PT-P710BT",
        family: Family::PtouchRaster,
        usb: UsbId {
            vendor: 0x04f9,
            product: 0x20af,
        },
        transports: Transports {
            usb: Verification::Untested,
            bluetooth: Some(Verification::Tested),
        },
        // SDP Serial Port and byte 4 of a live ESC i S reply.
        rfcomm_channel: Some(1),
        status_code: Some(0x76),
        head_pins: 128,
        dpi: 180,
        max_columns: 2000,
        media: &[
            tape("3.5", "3.5 mm tape", 4, 24),
            tape("6", "6 mm tape", 6, 32),
            tape("9", "9 mm tape", 9, 50),
            tape("12", "12 mm tape", 12, 70),
            tape("18", "18 mm tape", 18, 112),
            tape("24", "24 mm tape", 24, 128),
        ],
        features: Features {
            packbits: true,
            raster_mode_switch: true,
            auto_cut: true,
            page_setup: PageSetup::Explicit,
        },
    },
];

/// Every supported model, in registry order.
pub fn all() -> &'static [Model] {
    MODELS
}

/// The model used when a caller names none: the first registry entry.
pub fn default_model() -> &'static Model {
    &MODELS[0]
}

/// Look a model up by id.
pub fn find(id: &str) -> Result<&'static Model> {
    MODELS.iter().find(|model| model.id == id).ok_or_else(|| {
        Error::new(
            ErrorCode::UnknownModel,
            format!("Unknown printer model: {id}."),
        )
        .with_hint(format!(
            "Supported models: {}.",
            ids(MODELS.iter().map(|m| m.id))
        ))
    })
}

/// Look a model up by its USB identity.
pub fn by_usb(vendor: u16, product: u16) -> Option<&'static Model> {
    MODELS
        .iter()
        .find(|model| model.usb.vendor == vendor && model.usb.product == product)
}

impl Model {
    /// The driver for this model's protocol family.
    pub fn driver(&self) -> &'static dyn Driver {
        self.family.driver()
    }

    /// Look up a medium by id.
    pub fn media(&self, id: &str) -> Result<&'static Media> {
        self.media
            .iter()
            .find(|media| media.id == id)
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::UnknownMedia,
                    format!("{} does not support media {id:?}.", self.name),
                )
                .with_hint(format!(
                    "Supported media: {}.",
                    ids(self.media.iter().map(|m| m.id))
                ))
            })
    }

    /// The medium whose status width code matches what the printer reports.
    pub fn media_by_status_width(&self, width: u8) -> Option<&'static Media> {
        self.media.iter().find(|media| media.status_width == width)
    }

    /// Millimetres per dot along the medium.
    pub fn mm_per_dot(&self) -> f64 {
        25.4 / f64::from(self.dpi)
    }
}

fn ids<'a>(ids: impl Iterator<Item = &'a str>) -> String {
    ids.collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn registry_entries_are_complete_and_consistent() {
        let mut model_ids = HashSet::new();
        for model in all() {
            assert!(model_ids.insert(model.id), "duplicate model {}", model.id);
            assert!(find(model.id).is_ok());
            assert!(
                model.head_pins.is_multiple_of(8),
                "{}: head bytes",
                model.id
            );
            assert!(model.dpi > 0 && model.max_columns > 0);
            assert!(!model.media.is_empty(), "{}: no media", model.id);
            assert_eq!(by_usb(model.usb.vendor, model.usb.product), Some(model));
            let mut media_ids = HashSet::new();
            for media in model.media {
                assert!(media_ids.insert(media.id), "{}: duplicate media", model.id);
                assert!(media.band.height > 0);
                assert!(media.band.top + media.band.height <= model.head_pins);
                assert_eq!(model.media(media.id).ok(), Some(media));
                assert_eq!(model.media_by_status_width(media.status_width), Some(media));
            }
        }
    }

    #[test]
    fn bluetooth_entries_have_valid_channels() {
        for model in all() {
            assert_eq!(
                model.transports.bluetooth.is_some(),
                model.rfcomm_channel.is_some()
            );
            assert!(model.rfcomm_channel.is_none_or(|c| (1..=30).contains(&c)));
        }
    }

    #[test]
    fn unknown_ids_list_the_supported_ones() {
        let error = find("nope").unwrap_err();
        assert_eq!(error.code, ErrorCode::UnknownModel);
        assert!(error.hint.contains("pt-p700"));
        let error = default_model().media("13").unwrap_err();
        assert_eq!(error.code, ErrorCode::UnknownMedia);
        assert!(error.hint.contains("3.5, 6, 9, 12, 18, 24"));
    }

    #[test]
    fn pt_p700_bands_match_the_helper() {
        let model = find("pt-p700").unwrap();
        let band = |id| model.media(id).unwrap().band;
        assert_eq!(
            band("12"),
            Band {
                top: 26,
                height: 76
            }
        );
        assert_eq!(
            band("24"),
            Band {
                top: 0,
                height: 128
            }
        );
        assert_eq!(
            band("3.5"),
            Band {
                top: 52,
                height: 24
            }
        );
    }
}
