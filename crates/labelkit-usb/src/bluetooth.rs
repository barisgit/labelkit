//! Linux Bluetooth Classic. RFCOMM is a stream, not a USB packet interface.
use crate::Transport;
use bluer::rfcomm::{SocketAddr, Stream};
use labelkit::{Error, ErrorCode, Result};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWriteExt as _};
use tokio::runtime::{Builder, Handle, Runtime};
use tokio::time::timeout;

pub(crate) struct Link {
    stream: Stream,
    runtime: Runtime,
}

impl Link {
    pub(crate) fn connect(address: &str, channel: u8) -> Result<Self> {
        if Handle::try_current().is_ok() {
            return Err(unavailable(
                "run synchronous Bluetooth operations on a blocking thread outside Tokio",
            ));
        }
        let endpoint = SocketAddr::new(address.parse().map_err(unavailable)?, channel);
        let runtime = Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(unavailable)?;
        let stream = runtime
            .block_on(async { timeout(Duration::from_secs(15), open_channel(endpoint)).await })
            .map_err(unavailable)?
            .map_err(unavailable)?;
        Ok(Self { stream, runtime })
    }
}

// BlueZ may still be releasing the previous status/chain connection. Only retry
// EBUSY while opening a new socket, never a write or an established session.
async fn open_channel(endpoint: SocketAddr) -> std::io::Result<Stream> {
    for _ in 0..8 {
        match Stream::connect(endpoint).await {
            Err(e) if e.kind() == std::io::ErrorKind::ResourceBusy => {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            result => return result,
        }
    }
    Stream::connect(endpoint).await
}

impl Transport for Link {
    fn write(&mut self, data: &[u8]) -> Result<()> {
        let n = self
            .runtime
            .block_on(async { timeout(Duration::from_secs(5), self.stream.write(data)).await })
            .map_err(unavailable)?
            .map_err(unavailable)?;
        if n != data.len() {
            return Err(Error::new(
                ErrorCode::ShortWrite,
                format!("Incomplete RFCOMM write ({n} of {} bytes).", data.len()),
            ));
        }
        Ok(())
    }
    fn read(&mut self, buffer: &mut [u8], limit: Duration) -> Result<Option<usize>> {
        self.runtime
            .block_on(reply(&mut self.stream, buffer, limit))
    }
}

async fn reply(
    stream: &mut (impl AsyncRead + Unpin),
    buffer: &mut [u8],
    limit: Duration,
) -> Result<Option<usize>> {
    let mut received = 0;
    let result = timeout(limit, async {
        while received < buffer.len() {
            let n = stream
                .read(&mut buffer[received..])
                .await
                .map_err(unavailable)?;
            if n == 0 {
                return Err(unavailable("printer disconnected"));
            }
            received += n;
        }
        Ok(Some(received))
    })
    .await;
    match result {
        Ok(read) => read,
        Err(_) if received == 0 => Ok(None),
        Err(_) => Err(unavailable("timeout mid-reply")),
    }
}
fn unavailable(error: impl std::fmt::Display) -> Error {
    Error::new(ErrorCode::BluetoothUnavailable, format!("RFCOMM: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stream_silence_is_not_a_truncated_frame() -> std::io::Result<()> {
        Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                let (mut writer, mut reader) = tokio::io::duplex(16);
                let mut frame = [0; 3];
                let wait = Duration::from_millis(10);
                assert!(matches!(
                    reply(&mut reader, &mut frame, wait).await,
                    Ok(None)
                ));
                writer.write_all(b"abcdefg").await?;
                for expected in [b"abc", b"def"] {
                    assert!(matches!(
                        reply(&mut reader, &mut frame, wait).await,
                        Ok(Some(3))
                    ));
                    assert_eq!(&frame, expected);
                }
                assert!(reply(&mut reader, &mut frame, wait).await.is_err());
                drop(writer);
                assert!(reply(&mut reader, &mut frame, wait).await.is_err());
                Ok(())
            })
    }
}
