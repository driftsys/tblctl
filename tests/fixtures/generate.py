#!/usr/bin/env python3
"""Generate the committed classification fixtures without office applications."""

from pathlib import Path
from struct import pack
from xml.sax.saxutils import escape
from zipfile import ZIP_STORED, ZipFile, ZipInfo
from zlib import compress, crc32

import xlwt

ROOT = Path(__file__).resolve().parent
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
SML = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
WML = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
DATA = {
    "t0-revision-history": [
        ["Version", "Date", "Author", "Description"],
        ["0.1", "2026-01-10", "Alex", "Initial draft"],
        ["0.2", "2026-01-12", "Sam", "Clarify input limits"],
    ],
    "t1-small": [["Item", "Value"], ["Limit", "10"]],
    "t2-wide": [[f"Field {i}" for i in range(1, 10)], [str(i) for i in range(1, 10)]],
    "t3-merged": [["Item", "Value"], ["Shared", ""], ["Limit", "10"]],
    "t1-header-merged": [["Shared", ""], ["Limit", "10"]],
    "t3-header-data-merged": [["Shared", "Value"], ["", "10"]],
}

TIMES = [
    ("date", 44197, "yyyy-mm-dd"),
    ("date and time", 44197 + 37230 / 86400, "yyyy-mm-dd hh:mm:ss"),
    ("time of day", 8.5 / 24, "hh:mm"),
    ("midnight", 0, "hh:mm"),
    ("duration", 0.0625, "[h]:mm"),
    ("whole days", 2, "[h]:mm"),
]


def archive(path, entries):
    """Use fixed metadata and stored entries for byte-for-byte regeneration."""
    with ZipFile(path, "w") as out:
        for name, body in entries.items():
            info = ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.compress_type = ZIP_STORED
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            out.writestr(info, body)


def relationships(items):
    return (
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        + "".join(
            f'<Relationship Id="rId{i}" Type="{REL}/{kind}" Target="{target}"/>'
            for i, (kind, target) in enumerate(items, 1)
        )
        + "</Relationships>"
    )


def content_types(parts):
    return (
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        + "".join(f'<Override PartName="/{p}" ContentType="{t}"/>' for p, t in parts)
        + "</Types>"
    )


def png():
    """A PNG image of one white pixel, stored without compression."""
    def chunk(kind, body):
        return pack(">I", len(body)) + kind + body + pack(">I", crc32(kind + body))

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", pack(">IIBBBBB", 1, 1, 8, 0, 0, 0, 0))
        + chunk(b"IDAT", compress(b"\x00\xff", 0))
        + chunk(b"IEND", b"")
    )


def drawing_group(image):
    """The BIFF8 record MsoDrawingGroup with `image` (a PNG) in its picture store."""
    def art(version, instance, kind, body):
        return pack("<HHI", instance << 4 | version, kind, len(body)) + body

    uid = bytes(range(16))
    blip = art(0, 0x6E0, 0xF01E, uid + b"\xff" + image)  # OfficeArtBlipPNG
    # OfficeArtFBSE: PNG type twice, identifier, tag, size, reference count,
    # delay offset, usage, name length and two unused bytes.
    entry = art(2, 6, 0xF007, pack("<BB16sHIIIBBBB", 6, 6, uid, 0xFF, len(blip), 1, 0, 0, 0, 0, 0) + blip)
    store = art(0xF, 1, 0xF001, entry)  # OfficeArtBStoreContainer
    # OfficeArtFDGGBlock: highest shape identifier, number of identifier
    # clusters plus one, saved shapes and saved drawings.
    drawings = art(0, 0, 0xF006, pack("<IIII", 1024, 1, 0, 0))
    group = art(0xF, 0, 0xF000, drawings + store)  # OfficeArtDggContainer
    return pack("<HH", 0xEB, len(group)) + group


def xls(path, rows, merged, span=(1, 1, 0, 1), picture=False):
    """Merge the cells of `span` (first row, last row, first column, last column)."""
    r0, r1, c0, c1 = span
    book = xlwt.Workbook()
    sheet = book.add_sheet("Data")
    for r, row in enumerate(rows):
        for c, value in enumerate(row):
            if merged and r0 <= r <= r1 and c0 <= c <= c1:
                continue
            sheet.write(r, c, value)
    if merged:
        sheet.write_merge(r0, r1, c0, c1, "Shared")
    if picture:
        # xlwt cannot write this record. It goes after the link records, whose
        # length xlwt includes in the offsets of the sheets and the strings.
        links = book._Workbook__all_links_rec
        book._Workbook__all_links_rec = lambda: links() + drawing_group(png())
    book.save(str(path))


def bitmap():
    """An 8x8 red 24-bit BMP."""
    pixels = b"\0\0\xff" * 64
    header = pack("<IiiHHIIiiII", 40, 8, 8, 1, 24, 0, len(pixels), 0, 0, 0, 0)
    return b"BM" + pack("<IHHI", 54 + len(pixels), 0, 0, 54) + header + pixels


def xls_old_picture(path, *sheets, stream="Workbook"):
    """Pictures in the older ImData record, which xlwt writes after the cells.
    Each sheet is (name, rows, visible, picture)."""
    book = xlwt.Workbook()
    for name, rows, visible, picture in sheets:
        sheet = book.add_sheet(name)
        sheet.visibility = 0 if visible else 1
        for r, row in enumerate(rows):
            for c, value in enumerate(row):
                sheet.write(r, c, value)
        if picture:
            sheet.insert_bitmap_data(bitmap(), 4, 0)
    book.save(str(path))
    if stream != "Workbook":
        # The directory entry holds the name (64 bytes) and its length with the
        # final zero, in bytes.
        data = path.read_bytes()
        at = data.index("Workbook".encode("utf-16le"))
        name = stream.encode("utf-16le")
        entry = name.ljust(64, b"\0") + pack("<H", len(name) + 2)
        path.write_bytes(data[:at] + entry + data[at + 66 :])


def xls_times(path):
    """Dates, times of day and durations as numbers with a number format."""
    book = xlwt.Workbook(encoding="utf-8")
    sheet = book.add_sheet("Data")
    sheet.write(0, 0, "Case")
    sheet.write(0, 1, "Value")
    for i, (name, value, number_format) in enumerate(TIMES, 1):
        sheet.write(i, 0, name)
        sheet.write(i, 1, value, xlwt.easyxf(num_format_str=number_format))
    book.save(path)


def xlsx(path, rows, merged):
    body = ""
    for r, row in enumerate(rows, 1):
        cells = "".join(
            f'<c r="{chr(65 + c)}{r}" t="inlineStr"><is><t>{escape(v)}</t></is></c>'
            for c, v in enumerate(row)
        )
        body += f'<row r="{r}">{cells}</row>'
    merge = '<mergeCells count="1"><mergeCell ref="A2:B2"/></mergeCells>' if merged else ""
    archive(path, {
        "[Content_Types].xml": content_types([
            ("xl/workbook.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"),
            ("xl/worksheets/sheet1.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"),
        ]),
        "_rels/.rels": relationships([("officeDocument", "xl/workbook.xml")]),
        "xl/workbook.xml": f'<workbook xmlns="{SML}" xmlns:r="{REL}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>',
        "xl/_rels/workbook.xml.rels": relationships([("worksheet", "worksheets/sheet1.xml")]),
        "xl/worksheets/sheet1.xml": f'<worksheet xmlns="{SML}"><sheetData>{body}</sheetData>{merge}</worksheet>',
    })


def ods(path, rows, merged):
    body = ""
    for r, row in enumerate(rows):
        cells = ""
        for c, value in enumerate(row):
            if merged and r == 1 and c == 1:
                cells += "<table:covered-table-cell/>"
                continue
            span = ' table:number-columns-spanned="2"' if merged and r == 1 and c == 0 else ""
            cells += f'<table:table-cell office:value-type="string"{span}><text:p>{escape(value)}</text:p></table:table-cell>'
        body += f"<table:table-row>{cells}</table:table-row>"
    mime = "application/vnd.oasis.opendocument.spreadsheet"
    archive(path, {
        "mimetype": mime,
        "META-INF/manifest.xml": f'<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2"><manifest:file-entry manifest:full-path="/" manifest:media-type="{mime}"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>',
        "content.xml": '<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.2">'
        f'<office:body><office:spreadsheet><table:table table:name="Data">{body}</table:table></office:spreadsheet></office:body></office:document-content>',
    })


def docx(path, rows, merged):
    body = ""
    for r, row in enumerate(rows):
        cells = ""
        for c, value in enumerate(row):
            if merged and r == 1 and c == 1:
                continue
            span = '<w:tcPr><w:gridSpan w:val="2"/></w:tcPr>' if merged and r == 1 else ""
            cells += f"<w:tc>{span}<w:p><w:r><w:t>{escape(value)}</w:t></w:r></w:p></w:tc>"
        body += f"<w:tr>{cells}</w:tr>"
    grid = '<w:gridCol w:w="1440"/>' * len(rows[0])
    archive(path, {
        "[Content_Types].xml": content_types([
            ("word/document.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"),
        ]),
        "_rels/.rels": relationships([("officeDocument", "word/document.xml")]),
        "word/document.xml": f'<w:document xmlns:w="{WML}"><w:body><w:tbl><w:tblPr/><w:tblGrid>{grid}</w:tblGrid>{body}</w:tbl><w:sectPr/></w:body></w:document>',
    })


def varint(value):
    """Encode a BIFF12 record identifier or payload length."""
    result = bytearray()
    while value >= 128:
        result.append((value & 127) | 128)
        value >>= 7
    result.append(value)
    return bytes(result)


def record(kind, payload=b""):
    return varint(kind) + varint(len(payload)) + payload


def wide(value):
    encoded = value.encode("utf-16le")
    return pack("<I", len(encoded) // 2) + encoded


def xlsb(path, rows, picture=False):
    """Write minimal BIFF12 workbook and worksheet parts in an OPC package."""
    book = (
        record(0x83)  # BrtBeginBook
        + record(0x8F)  # BrtBeginBundleShs
        + record(0x9C, pack("<II", 0, 1) + wide("rId1") + wide("Data"))
        + record(0x90)  # BrtEndBundleShs
        + record(0x84)  # BrtEndBook
    )
    sheet = (
        record(0x81)  # BrtBeginSheet
        + record(0x94, pack("<IIII", 0, len(rows) - 1, 0, len(rows[0]) - 1))
        + record(0x91)  # BrtBeginSheetData
    )
    for r, row in enumerate(rows):
        # BrtRowHdr: row, style, height, flags, one column span.
        sheet += record(0x00, pack("<IIHBBBIII", r, 0, 300, 0, 0, 0, 1, 0, len(row) - 1))
        for c, value in enumerate(row):
            # BrtCellSt: column, style/flags, inline XLWideString.
            sheet += record(0x06, pack("<II", c, 0) + wide(value))
    sheet += record(0x92) + record(0x82)  # End sheet data and sheet.
    parts = [
        ("xl/workbook.bin", "application/vnd.ms-excel.sheet.binary.macroEnabled.main"),
        ("xl/worksheets/sheet1.bin", "application/vnd.ms-excel.worksheet"),
    ]
    media = {}
    if picture:
        parts.append(("xl/media/image1.png", "image/png"))
        media["xl/media/image1.png"] = png()
    archive(path, {
        "[Content_Types].xml": content_types(parts),
        "_rels/.rels": relationships([("officeDocument", "xl/workbook.bin")]),
        "xl/_rels/workbook.bin.rels": relationships([("worksheet", "worksheets/sheet1.bin")]),
        "xl/workbook.bin": book,
        "xl/worksheets/sheet1.bin": sheet,
        **media,
    })


def main():
    for name in ("t0-revision-history", "t1-small", "t2-wide", "t3-merged"):
        rows = DATA[name]
        for writer in (xls, xlsx, ods, docx):
            writer(ROOT / f"{name}.{writer.__name__}", rows, name == "t3-merged")
    xls(ROOT / "t1-header-merged.xls", DATA["t1-header-merged"], True, span=(0, 0, 0, 1))
    xls(ROOT / "t3-header-data-merged.xls", DATA["t3-header-data-merged"], True, span=(0, 1, 0, 0))
    xls(ROOT / "t0-picture.xls", DATA["t0-revision-history"], False, picture=True)
    xls(ROOT / "t3-picture.xls", DATA["t1-small"], False, picture=True)
    small = DATA["t1-small"]
    picture = ("Data", small, True, True)
    xls_old_picture(ROOT / "t3-old-picture.xls", picture)
    xls_old_picture(ROOT / "t3-old-picture-book.xls", picture, stream="Book")
    xls_old_picture(ROOT / "t3-old-picture-after-hidden.xls", ("Hidden", [], False, False), picture)
    xls_old_picture(
        ROOT / "t1-hidden-old-picture.xls", ("Data", small, True, False), ("Hidden", [], False, True)
    )
    xls_old_picture(
        ROOT / "t3-old-picture-second-sheet.xls",
        ("Data", small, True, False),
        ("Second", DATA["t3-merged"], True, True),
    )
    xls_times(ROOT / "times.xls")
    xlsb(ROOT / "t0-revision-history.xlsb", DATA["t0-revision-history"])
    xlsb(ROOT / "t3-unknown-merges.xlsb", DATA["t1-small"])
    xlsb(ROOT / "t3-wide-unknown-merges.xlsb", DATA["t2-wide"])
    xlsb(ROOT / "t3-picture.xlsb", DATA["t1-small"], picture=True)


if __name__ == "__main__":
    main()
