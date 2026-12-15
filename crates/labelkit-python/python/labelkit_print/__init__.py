"""labelkit: label printers as a library. See the crate docs and `labelkit --help`."""

from ._labelkit import (
    LabelkitError,
    Preview,
    canvas,
    confirm_cut,
    export_png,
    history,
    job,
    load_png,
    models,
    ManagedPrinter,
    Png,
    Printer,
    PrintResult,
    Svg,
    Template,
    render_svg,
    render_template,
    reprint,
    status,
    text,
)

Label = Preview


def print_label(preview, job_id, *, serial=None, dry_run=False, no_history=False):
    """Print a preview at most once per job id, returning the legacy outcome dict."""
    printer = ManagedPrinter(serial, dry_run=dry_run, no_history=no_history)
    return printer.print(preview, job_id).outcome


def print_pages(pages, job_id, *, serial=None, dry_run=False, no_history=False,
                chain=None, finish=False):
    """Print a batch, or one page in a named chain; finish feeds and cuts the tape."""
    printer = ManagedPrinter(serial, dry_run=dry_run, no_history=no_history)
    return printer.print_pages(pages, job_id, chain=chain, finish=finish).outcome


__all__ = [
    "Label",
    "ManagedPrinter",
    "Png",
    "Printer",
    "PrintResult",
    "Svg",
    "Template",
    "LabelkitError",
    "Preview",
    "canvas",
    "confirm_cut",
    "export_png",
    "history",
    "job",
    "load_png",
    "models",
    "print_label",
    "print_pages",
    "render_svg",
    "render_template",
    "reprint",
    "status",
    "text",
]
