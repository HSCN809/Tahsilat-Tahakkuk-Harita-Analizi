from types import SimpleNamespace

import pytest

from scraper import scraper


@pytest.mark.parametrize("files, expected", [
    # Yeni dosya sayfada önce ya da sonra listelense de son ayı içeren kalır
    ({"/2026/11/a.xls": "OCAK,EKİM", "/2026/12/b.xls": "OCAK,EKİM,KASIM"}, "OCAK,EKİM,KASIM"),
    ({"/2026/12/b.xls": "OCAK,EKİM,KASIM", "/2026/11/a.xls": "OCAK,EKİM"}, "OCAK,EKİM,KASIM"),
    # Karar yükleme tarihine değil içerikteki son aya göre verilir
    ({"/2026/11/a.xls": "KASIM", "/2026/12/b.xls": "EKİM"}, "KASIM"),
    # Son ay eşitse en son yüklenen kalır
    ({"/2026/12/b.xls": "KASIM,yeni", "/2026/11/a.xls": "KASIM,eski"}, "KASIM,yeni"),
    ({"/1/a.xls": "OCAK", "/2/b.xls": "MART", "/3/c.xls": "ŞUBAT"}, "MART"),
    # Biri indirilemez ya da okunamazsa sağlam olan kalır
    ({"/2026/11/a.xls": "EKİM", "/2026/12/b.xls": None}, "EKİM"),
    ({"/2026/11/a.xls": "EKİM", "/2026/12/b.xls": "bozuk"}, "EKİM"),
    ({"/2026/11/a.xls": "EKİM"}, "EKİM"),
])
def test_download_all_keeps_file_with_latest_month(tmp_path, monkeypatch, files, expected):
    def fake_get(self, href, **kwargs):
        if files[href] is None:
            raise OSError("indirilemedi")
        return SimpleNamespace(content=files[href].encode(), raise_for_status=lambda: None)

    def fake_open(path):
        text = path.read_text(encoding="utf-8")
        if text == "bozuk":
            raise ValueError(text)
        return SimpleNamespace(sheet_names=text.split(","), close=lambda: None)

    monkeypatch.setattr(scraper.requests.Session, "get", fake_get)
    monkeypatch.setattr(scraper, "_open_excel", fake_open)
    target = tmp_path / "2026"
    target.mkdir()

    downloaded = scraper.download_all([("01-Adana-2026", href, 2026) for href in files], {2026: target}, 2026)

    assert downloaded == [(target / "01-Adana-2026.xls", "2026")]
    assert [f.name for f in target.iterdir()] == ["01-Adana-2026.xls"]
    assert downloaded[0][0].read_text(encoding="utf-8") == expected
