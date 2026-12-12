#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "test fixtures fail loudly"
)]

//! labelkit-render at its public contract.

mod png;
mod svg;
mod text;

use labelkit::{Media, Model, models};

fn p700() -> &'static Model {
    models::find("pt-p700").unwrap()
}

fn media(id: &str) -> &'static Media {
    p700().media(id).unwrap()
}
