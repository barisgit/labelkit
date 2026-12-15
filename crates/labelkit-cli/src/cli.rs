//! Command-line grammar: one definition drives parsing, help, and validation.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

/// Exact label printing: render artwork to the printer's raster, print once per intent,
/// and keep a history that can reproduce any label.
#[derive(Debug, Parser)]
#[command(
    name = "labelkit",
    version,
    after_help = "Examples:
  labelkit canvas --tape 12 --length-mm 50
  labelkit text \"Xanthan Gum\" --tape 12
  labelkit --json render label.svg --tape 12 --font Bold.ttf
  labelkit --json print label.png --job-id xanthan-1
  labelkit --serial SERIAL print a.png --chain bench-1 --job-id a-1
  labelkit batch a.png b.png --job-id pair-1 --dry-run
  labelkit history citric

Offline: models, canvas, render, text, history, export, job, print --dry-run.
Run labelkit <command> --help for each command's flags and examples."
)]
pub struct Cli {
    /// Print one JSON envelope {ok, data | error{code, message, hint}} on stdout.
    #[arg(long, global = true)]
    pub json: bool,
    /// USB serial or bt:MODEL:AA:BB:CC:DD:EE:FF (Linux). Default: discover one USB printer.
    #[arg(long, global = true, value_name = "S")]
    pub serial: Option<String>,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List supported printer models, transport verification, media, and printable bands.
    #[command(after_help = "Example: labelkit --json models")]
    Models,
    /// Report the exact SVG canvas and printable band for a medium and length.
    #[command(after_help = "Example: labelkit --json canvas --tape 12 --length-mm 50")]
    Canvas {
        #[command(flatten)]
        target: Target,
        /// Content length in millimetres, rounded to whole dots.
        #[arg(long, value_name = "MM")]
        length_mm: f64,
    },
    /// Render SVG or a .svg.j2 template to exact 1-bit PNG previews.
    #[command(after_help = "Examples:
  labelkit --json render label.svg --tape 12 --font Bold.ttf
  labelkit render tag.svg.j2 --tape 9 --length-mm 50 --var name=A01
  labelkit render tag.svg.j2 --tape 9 --length-mm 50 --data tags.csv --output previews")]
    Render {
        /// SVG file with viewBox \"0 0 W <head pins>\", or - for stdin.
        svg: PathBuf,
        #[command(flatten)]
        template: TemplateFlags,
        #[command(flatten)]
        target: Target,
        /// Font file available to <text>; repeatable; the first is the default family.
        #[arg(long = "font", value_name = "FILE")]
        fonts: Vec<PathBuf>,
        #[command(flatten)]
        output: Output,
    },
    /// Render text (auto-fit) and an optional QR code to a 1-bit PNG preview.
    #[command(after_help = "Examples:
  labelkit text \"Xanthan Gum\" --tape 12
  labelkit --json text $'LOT 42\\nSN 0001' --qr https://example.com/42 --tape 24")]
    Text {
        /// Label text; use real newlines for more lines (at most 8).
        text: String,
        #[command(flatten)]
        target: Target,
        /// QR payload placed after the text.
        #[arg(long, value_name = "PAYLOAD")]
        qr: Option<String>,
        /// Font file; default is the bundled Roboto Mono.
        #[arg(long = "font", value_name = "FILE")]
        fonts: Vec<PathBuf>,
        #[command(flatten)]
        output: Output,
    },
    /// Read the connected printer's status, media, and errors; prints nothing.
    #[command(after_help = "Example: labelkit --json status")]
    Status,
    /// Print one PNG, SVG or .svg.j2 template, at most once per job id.
    #[command(after_help = "Examples:
  labelkit --json print label.png --job-id xanthan-1 --dry-run
  labelkit --json print label.png --job-id xanthan-1
  labelkit print label.svg --font Bold.ttf --job-id rack-4
  labelkit print tag.svg.j2 --var name=A01 --tape 9 --job-id tag-1 --dry-run
  labelkit --serial SERIAL print a.png --chain bench-1 --job-id a-1

Live SVG and template jobs detect the printer and tape. For --dry-run pass --tape.
For multiple records, render previews first and use batch.
Reuse the same --job-id when retrying: a completed id prints nothing again, an
uncertain one is refused until you inspect the label. A new copy is a new id.")]
    Print {
        /// Hold the last label for the next job in this named chain. Requires --serial.
        #[arg(long, value_name = "ID")]
        chain: Option<String>,
        #[command(flatten)]
        input: PrintInput,
        #[command(flatten)]
        job: JobFlags,
    },
    /// Print ordered labelkit PNGs as one job, cutting between labels with one initial feed.
    #[command(after_help = "Example: labelkit batch a.png b.png --job-id pair-1 --dry-run")]
    Batch {
        /// Two or more previews for the same model and tape, in print order.
        #[arg(required=true,num_args=2..,value_name="PNG")]
        pages: Vec<PathBuf>,
        #[command(flatten)]
        job: JobFlags,
    },
    /// Print the last label of an open chain, feed and cut. Requires the same --serial.
    #[command(
        after_help = "Example: labelkit --serial SERIAL finish last.png --chain bench-1 --job-id last-1
If no label remains, manually feed and cut, then use confirm-cut."
    )]
    Finish {
        /// Final labelkit preview PNG.
        png: PathBuf,
        /// Chain name used by print --chain.
        #[arg(long, value_name = "ID")]
        chain: String,
        #[command(flatten)]
        job: JobFlags,
    },
    /// Release a chain ONLY after physically feeding and cutting. Does not operate the cutter.
    #[command(after_help = "Example: labelkit confirm-cut --chain bench-1 --last-job a-1")]
    ConfirmCut {
        /// Chain to release.
        #[arg(long)]
        chain: String,
        /// Exact last job id in the chain, including an uncertain attempt.
        #[arg(long)]
        last_job: String,
    },
    /// Show the receipt for a job id.
    #[command(after_help = "Example: labelkit --json job xanthan-1")]
    Job {
        /// Job id.
        job_id: String,
    },
    /// Search printed labels by text and date, newest first.
    #[command(after_help = "Examples:
  labelkit batch a.png b.png --job-id pair-1 --dry-run
  labelkit history citric
  labelkit --json history --since 2026-03-01 --until 2026-03-31")]
    History {
        /// Substring of the label text, QR payload, or job id.
        query: Option<String>,
        /// Earliest day, YYYY-MM-DD (UTC).
        #[arg(long, value_name = "DATE")]
        since: Option<String>,
        /// Latest day, YYYY-MM-DD (UTC).
        #[arg(long, value_name = "DATE")]
        until: Option<String>,
        /// Most entries to show.
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// Save an exact archived PNG offline, without rendering or printing.
    #[command(after_help = "Example: labelkit export pair-1 --page 2 --output second.png")]
    Export {
        /// Job id of the archived print.
        #[arg(value_name = "JOB")]
        job_id: String,
        /// One-based page in print order.
        #[arg(long, default_value_t = 1)]
        page: usize,
        /// New PNG path (never overwritten).
        #[arg(long, value_name = "PATH")]
        output: PathBuf,
    },
    /// Print an archived label again exactly, as a new intent.
    #[command(after_help = "Example: labelkit --json reprint citric-1 --job-id citric-2 --dry-run")]
    Reprint {
        /// Job id of the archived print.
        source: String,
        #[command(flatten)]
        job: JobFlags,
    },
}

#[derive(Debug, Args)]
pub struct PrintInput {
    /// Exact 1-bit PNG at head height, raw .svg or trusted .svg.j2 template.
    pub file: PathBuf,
    #[command(flatten)]
    pub template: TemplateFlags,
    /// Font file for SVG text; repeatable; the first is the default family.
    #[arg(long = "font", value_name = "FILE")]
    pub fonts: Vec<PathBuf>,
    /// Require this media id. Required for PNGs without media metadata.
    #[arg(long, value_name = "MEDIA")]
    pub tape: Option<String>,
    /// Require this printer model. Offline default without metadata: pt-p700.
    #[arg(long, value_name = "ID")]
    pub model: Option<String>,
}

/// Model and medium to render for.
#[derive(Debug, Args)]
pub struct Target {
    /// Media id, such as 12 for 12 mm tape (see labelkit models).
    #[arg(long, value_name = "MEDIA")]
    pub tape: String,
    /// Printer model id; default is the first registry model (pt-p700).
    #[arg(long, value_name = "ID")]
    pub model: Option<String>,
}

/// Where a preview goes.
#[derive(Debug, Args)]
pub struct Output {
    /// New PNG path (never overwritten); default: a new file in the preview cache.
    #[arg(long, value_name = "PNG")]
    pub output: Option<PathBuf>,
}

/// Print intent flags.
#[derive(Debug, Args)]
pub struct JobFlags {
    /// Stable id for this print intent; reuse it on retries.
    #[arg(long, value_name = "ID")]
    pub job_id: String,
    /// Validate offline; no device, receipts, or history.
    #[arg(long)]
    pub dry_run: bool,
    /// Do not archive this print in history.
    #[arg(long)]
    pub no_history: bool,
}

/// Template mode: .j2 or --length-mm. Raw SVG keeps its own viewBox.
#[derive(Debug, Args)]
pub struct TemplateFlags {
    /// Template content length in mm (default 50 for .j2). Uses bundled Roboto Mono unless --font is given.
    #[arg(long, value_name = "MM")]
    pub length_mm: Option<f64>,
    /// String variable, repeatable. Cannot override geometry or data fields.
    #[arg(long = "var", value_name = "NAME=VALUE")]
    pub vars: Vec<String>,
    /// JSON object. Render also accepts JSON arrays or header CSV with --output `NEW_DIRECTORY`.
    #[arg(long, value_name = "FILE")]
    pub data: Option<PathBuf>,
}
