# labelkit-print

Render a label at your Brother P-touch printer’s exact resolution, inspect the PNG, then print the same pixels. The Python package runs the Rust engine directly; no CLI or printer is needed for previews.

```sh
uv add labelkit-print
```

Without uv, run `python -m pip install labelkit-print`. For the `labelkit` command, run `uv tool install labelkit-print`.

```python
import labelkit_print as lk

label = lk.text("SN 0001", "24", qr="https://example.com/sn/0001")
label.save("sn-0001.png")  # Creates a new file; never overwrites.

printer = lk.ManagedPrinter(dry_run=True)
result = printer.print(label, job_id="sn-0001")
assert result.outcome["dry_run"]
```

`"24"` selects 24 mm tape on the default PT-P700. Use `lk.models()` for other models and media. For custom artwork, use `lk.Svg`, `lk.Png` or a trusted `lk.Template`.

A dry run validates the job without contacting a printer or recording a receipt. To print, connect the printer and use `lk.ManagedPrinter()` instead. Reuse the same job ID when retrying the same intent; choose a new ID only for a new print. If a `lk.LabelkitError` reports `job_uncertain`, check the physical output before retrying.

[Printer compatibility and examples](https://github.com/barisgit/labelkit#readme) · [Source](https://github.com/barisgit/labelkit)
