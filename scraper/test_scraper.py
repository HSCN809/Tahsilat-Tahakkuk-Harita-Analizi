import sqlite3
from contextlib import closing
from types import SimpleNamespace

import pytest

from scraper import excel_parser, scraper
from scraper.excel_parser import AY_SIRALAMASI


@pytest.mark.parametrize("files, expected", [
    # Yeni dosya sayfada önce ya da sonra listelense de son ayı içeren kalır
    ({"/2026/11/a.xls": "OCAK,EKİM", "/2026/12/b.xls": "OCAK,EKİM,KASIM"}, "OCAK,EKİM,KASIM"),
    ({"/2026/12/b.xls": "OCAK,EKİM,KASIM", "/2026/11/a.xls": "OCAK,EKİM"}, "OCAK,EKİM,KASIM"),
    # Karar yükleme tarihine değil içerikteki son aya göre verilir
    ({"/2026/11/a.xls": "KASIM", "/2026/12/b.xls": "EKİM"}, "KASIM"),
    # Son ay eşitse en son yüklenen kalır
    ({"/2026/12/b.xls": "KASIM,yeni", "/2026/11/a.xls": "KASIM,eski"}, "KASIM,yeni"),
    ({"/1/a.xls": "OCAK", "/2/b.xls": "MART", "/3/c.xls": "ŞUBAT"}, "MART"),
    # Okunamayan dosya elenir
    ({"/2026/11/a.xls": "EKİM", "/2026/12/b.xls": "bozuk"}, "EKİM"),
    ({"/2026/11/a.xls": "EKİM"}, "EKİM"),
])
def test_download_all_keeps_file_with_latest_month(tmp_path, monkeypatch, files, expected):
    def fake_get(self, href, **kwargs):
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


def test_download_latest_fails_when_a_copy_is_missing(tmp_path, monkeypatch):
    def fake_download(session, text, href, target, idx, total):
        if href == "/2026/12/b.xls":
            return False, None
        (target / "a.xls").write_bytes(b"eski")
        return True, target / "a.xls"

    monkeypatch.setattr(scraper, "download_file", fake_download)
    monkeypatch.setattr(scraper, "_latest_month", lambda path: 10)
    assert scraper.download_latest(None, "a", ["/2026/11/a.xls", "/2026/12/b.xls"], tmp_path, 1, 1) == (False, None)


def make_year(folder, month_count, provinces=81, skip=(), text="yeni"):
    for code in range(1, provinces + 1):
        province = folder / f"{code:02d}_Il"
        province.mkdir(parents=True)
        for month in AY_SIRALAMASI[:month_count]:
            if (code, month) not in skip:
                (province / f"{month}.xlsx").write_text(text, encoding="utf-8")


@pytest.mark.parametrize("new, is_updated", [
    ({"month_count": 11}, True),
    ({"month_count": 11, "skip": {(22, "Kasım")}}, True),   # yeni ayda bakanlık kaynaklı tek eksik
    ({"month_count": 11, "provinces": 80}, False),          # bir il inmedi
    ({"month_count": 6}, False),                            # son ay geriye gidiyor
    ({"month_count": 11, "skip": {(5, "Mart")}}, False),    # eldeki bir ay eksiliyor
    ({"month_count": 0}, False),
])
def test_year_is_replaced_only_when_new_data_is_not_worse(tmp_path, monkeypatch, new, is_updated):
    root = tmp_path / "Tahsilat Tahakkuk Excel Dosyaları"
    old_2026 = root / "2026 Yılı İllere Göre Tahsilat Tahakkuk"
    old_2012 = root / "İllere Göre Tahsilat Tahakkuk 2012"
    make_year(old_2026, 7, text="eski")
    make_year(old_2012, 12, text="eski")
    stats = dict.fromkeys(["total_provinces_expected", "total_provinces_converted", "total_months_expected", "total_months_converted"], 0)
    monkeypatch.setattr(scraper, "download_all", lambda links, dirs, year: make_year(dirs[2026], **new))
    monkeypatch.setattr(scraper, "convert_all", lambda files, dirs: {**stats, "missing_data_list": []})

    assert scraper.update_year_folders([2026], [], root, 2026) == ([2026] if is_updated else [])

    expected = root / "İllere Göre Tahsilat Tahakkuk 2026" if is_updated else old_2026
    assert sorted(root.iterdir()) == sorted([old_2012, expected])
    assert (expected / "01_Il" / "Ocak.xlsx").read_text(encoding="utf-8") == ("yeni" if is_updated else "eski")
    assert len(list(old_2012.glob("*/*.xlsx"))) == 81 * 12
    assert not (tmp_path / "_yeni").exists()


def test_update_date_is_saved_only_after_a_download(tmp_path, monkeypatch):
    (tmp_path / "Yıl 2026" / "01_Adana").mkdir(parents=True)
    monkeypatch.setattr(excel_parser, "ana_klasor", tmp_path)
    monkeypatch.setattr(excel_parser, "process_year", lambda year, folder: (year, [{
        "year": year, "month": "Ocak", "category_id": "a", "category_clean": "a",
        "province": "Adana", "accrual": 1, "collection": 1, "ratio": 100,
    }], ["Ocak"], []))
    db = tmp_path / "test.db"

    def saved():
        with closing(sqlite3.connect(db)) as conn:
            return conn.execute("SELECT year, updated_on FROM year_updates").fetchall()

    excel_parser.export_all_to_sqlite([2026], db)
    assert saved() == []
    excel_parser.export_all_to_sqlite([2026], db, updated_on="2026-12-16")
    assert saved() == [(2026, "2026-12-16")]
    excel_parser.export_all_to_sqlite([2026], db)  # --etl-only tarihi değiştirmez
    assert saved() == [(2026, "2026-12-16")]
