"""Journey 5 (Python): render a serial + QR label, preview it, and validate the print offline."""

import pytest


@pytest.fixture()
def labelkit(tmp_path, monkeypatch):
    monkeypatch.setenv("XDG_STATE_HOME", str(tmp_path / "state"))
    monkeypatch.setenv("XDG_CACHE_HOME", str(tmp_path / "cache"))
    import labelkit_print as labelkit

    return labelkit


def test_public_types_use_package_namespace(labelkit):
    for name in labelkit.__all__:
        item = getattr(labelkit, name)
        if isinstance(item, type):
            assert item.__module__ == "labelkit_print"


def test_models_and_canvas(labelkit):
    assert labelkit.models()[0]["id"] == "pt-p700"
    cube = next(m for m in labelkit.models() if m["id"] == "pt-p710bt")
    assert cube["transports"] == {"usb": "untested", "bluetooth": "tested"}
    canvas = labelkit.canvas("12", 50)
    assert canvas["pixels"] == (354, 128)
    assert canvas["printable"]["top"] == 26


def test_serial_qr_label_renders_saves_and_dry_runs(labelkit, tmp_path):
    preview = labelkit.text("SN 0001", "24", qr="https://example.com/sn/0001")
    info = preview.info()
    assert info["media"] == "24"
    assert preview.source()["qr"] == "https://example.com/sn/0001"
    assert preview.save(tmp_path / "sn.png").exists()
    loaded = labelkit.load_png(preview.png())
    assert loaded.info()["digest"] == info["digest"]
    result = labelkit.print_label(loaded, "sn-0001", dry_run=True)
    assert result["dry_run"] is True
    assert result["digest"] == info["digest"]
    assert not (tmp_path / "state" / "labelkit").exists()


def test_page_sequences_validate_offline_without_recording_a_job(labelkit, tmp_path):
    first = labelkit.text("First", "12")
    second = labelkit.load_png(labelkit.text("Second", "12").png())
    dry_run = dict(dry_run=True, no_history=True)
    chain = dict(**dry_run, serial="offline-serial", chain="offline-chain")

    batch = labelkit.print_pages([first, second], "offline-batch", **dry_run)
    assert batch["job_id"] == "offline-batch"
    assert batch["dry_run"] is True
    assert batch["printer_checked"] is False
    assert batch["mode"] == "batch"
    assert [page["digest"] for page in batch["pages"]] == [
        first.info()["digest"],
        second.info()["digest"],
    ]
    step = labelkit.print_pages([first], "offline-chain-1", **chain)
    assert step["mode"] == "chain"
    assert step["chain"] == "offline-chain"
    finish = labelkit.print_pages([second], "offline-chain-2", **chain, finish=True)
    assert finish["mode"] == "finish"
    assert finish["chain"] == "offline-chain"

    for pages, job_id, options in [
        ([first], "bad-batch", dry_run),
        ([first, second], "bad-chain", chain),
        ([first], "no-serial", dict(**dry_run, chain="offline-chain")),
        ([first, second], "no-chain", dict(**dry_run, finish=True)),
    ]:
        with pytest.raises(labelkit.LabelkitError) as error:
            labelkit.print_pages(pages, job_id, **options)
        assert error.value.code == "invalid_sequence"
        assert error.value.hint
    assert not (tmp_path / "state" / "labelkit").exists()


def test_cut_confirmation_reports_invalid_last_job_id(labelkit):
    with pytest.raises(labelkit.LabelkitError) as error:
        labelkit.confirm_cut("offline-chain", "!")
    assert error.value.code == "invalid_job_id"
    assert error.value.hint


def test_errors_carry_code_and_hint(labelkit):
    with pytest.raises(labelkit.LabelkitError) as error:
        labelkit.canvas("13", 50)
    assert error.value.code == "unknown_media"
    assert error.value.hint
    svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 128"><text y="70">A</text></svg>'
    with pytest.raises(labelkit.LabelkitError) as error:
        labelkit.render_svg(svg, "24")
    assert error.value.code == "font_required"
    with pytest.raises(labelkit.LabelkitError) as error:
        labelkit.job("never-printed")
    assert error.value.code == "job_not_found"
    assert labelkit.history("nothing") == []


def test_template_and_export(labelkit):
    svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="{{ canvas.view_box }}">{{ fit_text(name,0,printable.top,canvas.width,printable.height) }}</svg>'
    assert len(labelkit.render_template(svg, '9', 50, {'name': 'A&B'}).png()) > 100
    with pytest.raises(labelkit.LabelkitError) as error:
        labelkit.render_template(svg, '9', 50, {})
    assert error.value.code == 'invalid_template'
    with pytest.raises(labelkit.LabelkitError):
        labelkit.export_png('absent-template-job')


def test_printers_accept_prepared_labels_without_png_plumbing(labelkit, tmp_path):
    printer = labelkit.Printer(serial="offline-serial")
    assert not hasattr(printer, "history")
    managed = labelkit.ManagedPrinter(serial="offline-serial", dry_run=True)
    label = labelkit.text("Ready", "12")
    assert isinstance(label, labelkit.Label)
    result = managed.print(label, job_id="ready")
    assert isinstance(result, labelkit.PrintResult)
    assert result.label is result.labels[0]
    assert result.label.png() == label.png()
    assert result.receipt is None
    assert result.outcome["dry_run"] is True
    batch = managed.print_pages([label, labelkit.text("Second", "12")], job_id="pair")
    assert len(batch.labels) == 2
    assert batch.label is None
    assert batch.labels[1].source()["text"] == "Second"
    assert not (tmp_path / "state" / "labelkit").exists()


def test_direct_artwork_and_offline_render(labelkit, tmp_path):
    path = tmp_path / "serial.svg"
    path.write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="{{ canvas.view_box }}">'
        '{{ fit_text(name,0,printable.top,canvas.width,printable.height) }}</svg>',
        encoding="utf-8",
    )
    template = labelkit.Template.load(path, 50, {"name": "A&B"})
    managed = labelkit.ManagedPrinter(dry_run=True)
    printer = labelkit.Printer()
    direct = managed.print(template, job_id="template", tape="12")
    assert direct.label.source()["text"] == "A&B"
    assert direct.label.png() == printer.render(template, tape="12").png()
    assert managed.render(template, job_id="template", tape="9").info()["media"] == "9"
    assert printer.render(direct.label).png() == direct.label.png()
    assert managed.render(direct.label).png() == direct.label.png()

    svg = ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 354 128">'
           '<rect x="30" y="40" width="40" height="40"/></svg>')
    rendered = managed.print(labelkit.Svg(svg), job_id="svg", tape="12").label
    assert rendered.svg() == svg
    loaded = managed.print(labelkit.Png(rendered.png()), job_id="png").label
    assert loaded.save(tmp_path / "exact.png").read_bytes() == rendered.png()
    with pytest.raises(labelkit.LabelkitError) as error:
        managed.print(template, job_id="missing-tape")
    assert error.value.code == "media_required"
    with pytest.raises(labelkit.LabelkitError) as error:
        managed.print(rendered, job_id="different-tape", tape="9")
    assert error.value.code == "media_conflict"
    assert not (tmp_path / "state" / "labelkit").exists()


def test_managed_journal_lookups(labelkit):
    managed = labelkit.ManagedPrinter(dry_run=True)
    assert managed.history("missing") == []
    with pytest.raises(labelkit.LabelkitError) as error:
        managed.job("missing")
    assert error.value.code == "job_not_found"
    with pytest.raises(labelkit.LabelkitError) as error:
        managed.reprint("missing", job_id="new-intent")
    assert error.value.code == "job_not_found"


def test_partial_geometry_preserves_prepared_artwork(labelkit):
    label = labelkit.text("A", "12", model="pt-p710bt")
    for printer in (labelkit.Printer(), labelkit.ManagedPrinter(dry_run=True)):
        for art in (label, labelkit.Png(label.png())):
            assert printer.render(art, tape="12").png() == label.png()
            assert printer.render(art, model="pt-p710bt").png() == label.png()
            for args, code in [({"model": "pt-p700"}, "model_conflict"),
                               ({"tape": "9"}, "media_conflict")]:
                with pytest.raises(labelkit.LabelkitError) as error:
                    printer.render(art, **args)
                assert error.value.code == code
