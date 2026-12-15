//! Explicit Bluetooth destinations never participate in USB discovery.
use crate::{Printer, Transport, discover};
use labelkit::{Error, ErrorCode, Model, Result, models};

/// A selected model and endpoint. Opening the endpoint happens under the device lock.
pub struct Target<'a> {
    model: &'static Model,
    serial: Option<&'a str>,
    bluetooth: Option<(&'a str, u8)>,
}

impl<'a> Target<'a> {
    /// Resolve a status request without opening a connection.
    pub fn select(serial: Option<&'a str>) -> Result<Self> {
        if let Some(target) = Self::bluetooth(serial)? {
            return Ok(target);
        }
        let found: Vec<_> = discover()?
            .into_iter()
            .filter(|d| serial.is_none_or(|s| d.serial.as_deref() == Some(s)))
            .collect();
        let [one] = found.as_slice() else {
            return Err(selection(format!(
                "Found {} matching printers; expected one.",
                found.len()
            )));
        };
        Self::for_model(models::find(one.model)?, serial)
    }

    /// Select a destination for an already rendered label.
    pub fn for_model(model: &'static Model, serial: Option<&'a str>) -> Result<Self> {
        if let Some(target) = Self::bluetooth(serial)? {
            if target.model != model {
                return Err(Error::new(
                    ErrorCode::ModelMismatch,
                    "Bluetooth selector and preview models differ.",
                ));
            }
            return Ok(target);
        }
        Ok(Self {
            model,
            serial,
            bluetooth: None,
        })
    }

    fn bluetooth(serial: Option<&'a str>) -> Result<Option<Self>> {
        let Some(rest) = serial.and_then(|s| s.strip_prefix("bt:")) else {
            return Ok(None);
        };
        let invalid = || selection("Expected bt:MODEL:AA:BB:CC:DD:EE:FF.");
        let (id, address) = rest.split_once(':').ok_or_else(invalid)?;
        if address.len() != 17
            || !address
                .split(':')
                .all(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(invalid());
        }
        let model = models::find(id)?;
        let channel = model
            .rfcomm_channel
            .ok_or_else(|| selection(format!("{} does not support Bluetooth.", model.name)))?;
        Ok(Some(Self {
            model,
            serial,
            bluetooth: Some((address, channel)),
        }))
    }

    /// Open exactly this endpoint. Never fall back to another transport.
    pub fn open(self) -> Result<Printer<Box<dyn Transport>>> {
        if let Some((address, channel)) = self.bluetooth {
            #[cfg(target_os = "linux")]
            return Ok(Printer::new(
                self.model,
                self.serial.unwrap_or_default().into(),
                crate::bluetooth::Link::connect(address, channel)?,
            )
            .boxed());
            #[cfg(not(target_os = "linux"))]
            return Err(Error::new(
                ErrorCode::BluetoothUnavailable,
                format!("RFCOMM ({address}, channel {channel}) requires Linux."),
            ));
        }
        Printer::open(self.model, self.serial).map(Printer::boxed)
    }
}
fn selection(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::PrinterSelection, message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bluetooth_is_explicit_and_never_redirects_a_label() {
        let selector = Some("bt:pt-p710bt:00:11:22:33:44:55");
        assert!(Target::select(selector).is_ok());
        assert!(
            matches!(Target::for_model(models::default_model(),selector),Err(e) if e.code==ErrorCode::ModelMismatch)
        );
        for bad in ["bt:pt-p700:00:11:22:33:44:55", "bt:pt-p710bt:FF", "bt:"] {
            assert!(
                matches!(Target::select(Some(bad)),Err(e) if e.code==ErrorCode::PrinterSelection)
            );
        }
    }
}
