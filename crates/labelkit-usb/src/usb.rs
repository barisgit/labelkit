//! USB transport over `nusb`, discovery, and printer selection.

use std::time::Duration;

use labelkit::{Error, ErrorCode, Model, Result, models};
use nusb::transfer::{Buffer, Bulk, In, Out};
use nusb::{Endpoint, MaybeFuture as _};
use serde::Serialize;

use crate::Printer;

const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const ENDPOINT_OUT: u8 = 0x02;
const ENDPOINT_IN: u8 = 0x81;
const INTERFACE: u8 = 0;

/// A supported printer found on USB.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Discovered {
    /// Model id.
    pub model: &'static str,
    /// USB serial number, when the device reports one.
    pub serial: Option<String>,
}

/// Bulk endpoints of one claimed USB printer interface. Released (and on Linux, the
/// kernel driver reattached) on drop.
pub struct UsbTransport {
    out: Endpoint<Bulk, Out>,
    input: Endpoint<Bulk, In>,
}

/// List every connected printer whose USB id is in the model registry. Opens nothing.
pub fn discover() -> Result<Vec<Discovered>> {
    Ok(devices()?
        .into_iter()
        .map(|(model, info)| Discovered {
            model: model.id,
            serial: info.serial_number().map(str::to_owned),
        })
        .collect())
}

fn devices() -> Result<Vec<(&'static Model, nusb::DeviceInfo)>> {
    let list = nusb::list_devices().wait().map_err(unavailable)?;
    Ok(list
        .filter_map(|info| models::by_usb(info.vendor_id(), info.product_id()).map(|m| (m, info)))
        .collect())
}

impl Printer<UsbTransport> {
    /// Open the one connected `model` printer, or the one with `serial`.
    pub fn open(model: &'static Model, serial: Option<&str>) -> Result<Self> {
        let matches: Vec<_> = devices()?
            .into_iter()
            .filter(|(found, info)| {
                *found == model && serial.is_none_or(|s| info.serial_number() == Some(s))
            })
            .map(|(_, info)| info)
            .collect();
        let [info] = matches.as_slice() else {
            return Err(Error::new(
                ErrorCode::PrinterSelection,
                format!(
                    "Found {} matching {} printers; expected one.",
                    matches.len(),
                    model.name
                ),
            ));
        };
        let device = info.open().wait().map_err(unavailable)?;
        let interface = device
            .detach_and_claim_interface(INTERFACE)
            .wait()
            .map_err(unavailable)?;
        let transport = UsbTransport {
            out: interface
                .endpoint::<Bulk, Out>(ENDPOINT_OUT)
                .map_err(unavailable)?,
            input: interface
                .endpoint::<Bulk, In>(ENDPOINT_IN)
                .map_err(unavailable)?,
        };
        let serial = info.serial_number().unwrap_or_default().to_owned();
        Ok(Printer::new(model, serial, transport))
    }
}

impl crate::Transport for UsbTransport {
    fn write(&mut self, data: &[u8]) -> Result<()> {
        let completion = self
            .out
            .transfer_blocking(Buffer::from(data.to_vec()), WRITE_TIMEOUT);
        if completion.status.is_err() || completion.actual_len != data.len() {
            return Err(Error::new(
                ErrorCode::ShortWrite,
                format!(
                    "Incomplete USB write ({} of {} bytes).",
                    completion.actual_len,
                    data.len()
                ),
            ));
        }
        Ok(())
    }

    fn read(&mut self, buffer: &mut [u8], timeout: Duration) -> Result<Option<usize>> {
        // One IN transfer stays pending across timeouts, so no reply is lost between reads.
        if self.input.pending() == 0 {
            let packet = self.input.max_packet_size().max(buffer.len());
            let request = self.input.allocate(packet);
            self.input.submit(request);
        }
        let Some(completion) = self.input.wait_next_complete(timeout) else {
            return Ok(None);
        };
        completion.status.map_err(unavailable)?;
        let n = completion.actual_len.min(buffer.len());
        buffer[..n].copy_from_slice(&completion.buffer[..n]);
        Ok(Some(completion.actual_len))
    }
}

fn unavailable(error: impl std::fmt::Display) -> Error {
    Error::new(ErrorCode::UsbUnavailable, format!("USB: {error}"))
}
