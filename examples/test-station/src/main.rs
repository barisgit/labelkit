//! A test station prints one label per passed unit: serial number plus a QR link.
//!
//! `cargo run -p test-station -- SN-0001 --dry-run` validates offline; without `--dry-run`
//! it prints once on the connected printer, and rerunning for the same serial is a no-op.

use std::io::{self, Write as _};
use std::process::ExitCode;

use labelkit_ops::labelkit::{Result, models};
use labelkit_ops::{Fonts, Label, ManagedPrinter};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dry_run = args.iter().any(|a| a == "--dry-run");
    let Some(serial) = args.iter().find(|a| !a.starts_with("--")) else {
        let _ = writeln!(io::stderr(), "usage: test-station <SERIAL> [--dry-run]");
        return ExitCode::from(2);
    };
    match label(serial, dry_run) {
        Ok(summary) => {
            let _ = writeln!(io::stdout(), "{summary}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            let _ = writeln!(
                io::stderr(),
                "error[{}]: {}\nhint: {}",
                error.code,
                error.message,
                error.hint
            );
            ExitCode::from(error.kind().exit_code())
        }
    }
}

fn label(serial: &str, dry_run: bool) -> Result<String> {
    let model = models::default_model();
    let media = model.media("24")?;
    let qr = format!("https://example.com/units/{serial}");
    let preview = labelkit_ops::text(model, media, serial, Some(&qr), &Fonts::bundled())?;
    let label = Label::from(preview);
    let printer = ManagedPrinter::connect(None)?.dry_run(dry_run);
    let result = printer.print(&label, serial)?;
    Ok(match result.receipt {
        None => {
            let info = label.preview().label.info();
            format!(
                "dry run: {serial} on {} mm, {} dots, digest {}",
                info.media, info.pixels[0], info.digest
            )
        }
        Some(receipt) if receipt.no_op => format!("{serial} was already printed"),
        Some(_) => format!("printed {serial}"),
    })
}
