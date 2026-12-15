"""Journey 5 (Python): render a serial + QR label, preview it, and validate the print offline."""

import pytest


@pytest.fixture()
def labelkit(tmp_path, monkeypatch):
    monkeypatch.setenv("XDG_STATE_HOME", str(tmp_path / "state"))
    monkeypatch.setenv("XDG_CACHE_HOME", str(tmp_path / "cache"))
    import labelkit

    return labelkit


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
