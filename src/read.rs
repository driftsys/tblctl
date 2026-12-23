//! Reads tables from Markdown, CSV, workbook and DOCX files.

use crate::colour;
use crate::error::Error;
use crate::markdown;
use crate::table::{Facts, Grid};
use anyhow::{Context, Result};
use calamine::{Data, Dimensions, Reader, SheetType, SheetVisible, Sheets};
use std::collections::HashSet;
use std::io::Read as _;
use std::path::Path;

/// Returns every table in `path`, in file order. Hidden sheets are skipped.
pub fn tables(path: &Path) -> std::result::Result<Vec<Grid>, Error> {
    let file = path.display().to_string();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let read = match ext.as_str() {
        "md" | "markdown" => markdown_tables(path, &file),
        "csv" => csv_table(path, &file).map(|g| vec![g]),
        "xlsx" | "xlsm" | "xls" | "xlsb" | "ods" => workbook_tables(path, &file),
        "docx" => docx_tables(path, &file),
        _ => {
            return Err(Error::UnsupportedType {
                message: format!(
                    "{file}: unsupported file type (expected md, csv, xlsx, xls, xlsb, ods or docx)"
                ),
                file,
            })
        }
    };
    let mut grids = read.map_err(|err| Error::ReadFailed {
        file: file.clone(),
        message: chain_message(&err),
    })?;
    for g in &mut grids {
        g.normalise();
    }
    Ok(grids)
}

/// Joins an error chain with ": ", leaving out each cause whose text is
/// already part of an earlier message (calamine repeats its I/O cause).
fn chain_message(err: &anyhow::Error) -> String {
    let mut parts: Vec<String> = Vec::new();
    for cause in err.chain() {
        let text = cause.to_string();
        if !parts.iter().any(|p| p.contains(&text)) {
            parts.push(text);
        }
    }
    parts.join(": ")
}

fn markdown_tables(path: &Path, file: &str) -> Result<Vec<Grid>> {
    let text = std::fs::read_to_string(path).with_context(|| file.to_string())?;
    Ok(markdown::tables(&text)
        .into_iter()
        .map(|t| markdown_grid(file, t))
        .collect())
}

/// Replaces each `<br>`, `<br/>` or `<br />` (any case) with a newline and
/// removes the backslash of each CommonMark backslash escape (a backslash
/// before ASCII punctuation).
fn unescape_cell(cell: &str) -> String {
    let mut out = String::with_capacity(cell.len());
    let mut rest = cell;
    while let Some(i) = rest.find(['<', '\\']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if let Some(rest_after) = tail.strip_prefix('\\') {
            match rest_after.chars().next() {
                Some(c) if c.is_ascii_punctuation() => {
                    out.push(c);
                    rest = &rest_after[1..];
                }
                _ => {
                    out.push('\\');
                    rest = rest_after;
                }
            }
            continue;
        }
        let end = tail.find('>').map(|e| e + 1);
        let tag = end.map(|e| tail[..e].to_ascii_lowercase().replace(' ', ""));
        match (end, tag.as_deref()) {
            (Some(e), Some("<br>" | "<br/>")) => {
                out.push('\n');
                rest = &tail[e..];
            }
            _ => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Converts a parsed Markdown table to a grid. `<br>` becomes a newline and
/// backslash escapes are removed. The longest cell is measured on the raw
/// source cells, before this unescaping.
pub fn markdown_grid(file: &str, t: markdown::Table) -> Grid {
    let mut rows = vec![t.header];
    rows.extend(t.rows);
    let longest = rows
        .iter()
        .flatten()
        .map(|c| markdown::visible_len(c))
        .max()
        .unwrap_or(0);
    let rows = rows
        .into_iter()
        .map(|r| r.iter().map(|c| unescape_cell(c)).collect())
        .collect();
    Grid {
        file: file.to_string(),
        name: format!("line {}", t.line),
        rows,
        facts: Facts {
            visible_sheets: 1,
            markdown_longest_cell: Some(longest),
            ..Facts::default()
        },
    }
}

fn csv_table(path: &Path, file: &str) -> Result<Grid> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_path(path)
        .with_context(|| file.to_string())?;
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record.with_context(|| file.to_string())?;
        rows.push(record.iter().map(str::to_string).collect());
    }
    Ok(Grid {
        file: file.to_string(),
        name: "data".to_string(),
        rows,
        facts: Facts {
            visible_sheets: 1,
            ..Facts::default()
        },
    })
}

fn cell_text(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", *f as i64),
        Data::DateTime(dt) if dt.is_duration() => {
            hours_minutes_seconds((dt.as_f64() * MS_PER_DAY).round() as i64)
        }
        // A serial number from 0 to 1 is a time of day without a date. With
        // the 1904 date system it can also be a time on 1904-01-01: the cell
        // value does not hold the number format, which would tell them apart.
        Data::DateTime(dt) if (0.0..1.0).contains(&dt.as_f64()) => {
            let ms = (dt.as_f64() * MS_PER_DAY).round() as i64;
            hours_minutes_seconds(ms % MS_PER_DAY as i64)
        }
        Data::DateTime(dt) => match dt.as_datetime() {
            Some(t) if t.time() == chrono::NaiveTime::MIN => t.format("%Y-%m-%d").to_string(),
            Some(t) => t.format("%Y-%m-%d %H:%M:%S").to_string(),
            None => d.to_string(),
        },
        // ODS dates: `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM:SS`.
        Data::DateTimeIso(s) => match s.split_once('T') {
            Some((date, "00:00:00")) => date.to_string(),
            Some((date, time)) => format!("{date} {time}"),
            None => s.clone(),
        },
        // ODS durations and times of day.
        Data::DurationIso(s) => match iso_duration_ms(s) {
            Some(ms) => hours_minutes_seconds(ms),
            None => s.clone(),
        },
        other => other.to_string(),
    }
}

const MS_PER_DAY: f64 = 86_400_000.0;

/// `HH:MM:SS`, with `.mmm` when the milliseconds are not zero. The hours are
/// not limited to 24.
fn hours_minutes_seconds(ms: i64) -> String {
    let sign = if ms < 0 { "-" } else { "" };
    let ms = ms.unsigned_abs();
    let (s, ms) = (ms / 1000, ms % 1000);
    let text = format!("{sign}{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
    if ms == 0 {
        text
    } else {
        format!("{text}.{ms:03}")
    }
}

/// Milliseconds of an ISO 8601 duration in days, hours, minutes and seconds.
fn iso_duration_ms(text: &str) -> Option<i64> {
    let (sign, rest) = match text.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, text),
    };
    let rest = rest.strip_prefix('P')?;
    let (days, time) = rest.split_once('T').unwrap_or((rest, ""));
    let mut total = 0.0;
    let mut parts = 0;
    for (mut part, units) in [
        (days, &[('D', MS_PER_DAY)][..]),
        (time, &[('H', 3_600_000.0), ('M', 60_000.0), ('S', 1000.0)]),
    ] {
        for (unit, ms) in units {
            if let Some((number, rest)) = part.split_once(*unit) {
                if !number.starts_with(|c: char| c.is_ascii_digit()) {
                    return None;
                }
                total += number.parse::<f64>().ok()? * ms;
                part = rest;
                parts += 1;
            }
        }
        if !part.is_empty() {
            return None;
        }
    }
    (parts > 0).then_some((sign * total).round() as i64)
}

fn workbook_tables(path: &Path, file: &str) -> Result<Vec<Grid>> {
    let mut wb: Sheets<_> = calamine::open_workbook_auto(path).with_context(|| file.to_string())?;
    let visible: Vec<String> = wb
        .sheets_metadata()
        .iter()
        .filter(|s| s.visible == SheetVisible::Visible && s.typ == SheetType::WorkSheet)
        .map(|s| s.name.clone())
        .collect();
    let pictures: Vec<String> = wb
        .pictures_with_metadata()
        .into_iter()
        .map(|p| p.sheet_name)
        .collect();
    let any_unmatched_picture = pictures.iter().any(String::is_empty);
    let mut ods_content = match wb {
        Sheets::Ods(_) => ods::content(path).with_context(|| file.to_string())?,
        _ => Default::default(),
    };
    // calamine reports picture positions for XLSX only. For XLS and XLSB it
    // lists the workbook's pictures without their sheet, so one with pictures
    // cannot say which sheet holds them. It does not list the pictures of
    // older XLS records, which `xls` finds with their sheet.
    let mut images_unknown = images_unknown(&wb);
    let mut old_pictures = HashSet::new();
    if let Sheets::Xls(_) = wb {
        let sheets = wb.sheets_metadata();
        match xls::old_pictures(path).filter(|found| found.len() == sheets.len()) {
            Some(found) => {
                let named = sheets.iter().zip(found).filter(|(_, found)| *found);
                old_pictures.extend(named.map(|(s, _)| s.name.clone()));
            }
            None => images_unknown = Some("XLS"),
        }
    }
    let colours = match wb {
        Sheets::Xlsx(_) => colour::xlsx_meaningful(path),
        _ => Default::default(),
    };
    let mut out = Vec::new();
    for name in &visible {
        let range = wb
            .worksheet_range(name)
            .with_context(|| format!("{file}: sheet {name}"))?;
        let (r0, c0) = range.start().unwrap_or((0, 0));
        let mut rows: Vec<Vec<String>> = range
            .rows()
            .map(|r| r.iter().map(cell_text).collect())
            .collect();
        let formulas = wb
            .worksheet_formula(name)
            .map(|f| f.used_cells().any(|(_, _, s)| !s.is_empty()))
            .unwrap_or(false);
        let merges = match &wb {
            Sheets::Ods(_) => ods_content.merges.remove(name).unwrap_or_default(),
            _ => merges(&mut wb, name),
        };
        let (r1, c1) = range.end().unwrap_or((0, 0));
        let mut data_merges = false;
        for m in &merges {
            // A merge wholly outside the used range (formatting only) holds
            // no data; a merge partly outside is clipped to the range.
            if range.is_empty() || m.end.0 < r0 || m.end.1 < c0 || m.start.0 > r1 || m.start.1 > c1
            {
                continue;
            }
            let (sr, sc) = (
                (m.start.0.max(r0) - r0) as usize,
                (m.start.1.max(c0) - c0) as usize,
            );
            let (er, ec) = (
                (m.end.0.min(r1) - r0) as usize,
                (m.end.1.min(c1) - c0) as usize,
            );
            if er > 0 {
                data_merges = true;
            }
            // Flatten by repeating the top-left value over the merged range.
            let value = rows
                .get(sr)
                .and_then(|r| r.get(sc))
                .cloned()
                .unwrap_or_default();
            for row in rows.iter_mut().take(er + 1).skip(sr) {
                for cell in row.iter_mut().take(ec + 1).skip(sc) {
                    cell.clone_from(&value);
                }
            }
        }
        out.push(Grid {
            file: file.to_string(),
            name: name.clone(),
            rows,
            facts: Facts {
                data_merges,
                merges_unknown: matches!(wb, Sheets::Xlsb(_)),
                formulas,
                images: any_unmatched_picture
                    || pictures.iter().any(|p| p == name)
                    || ods_content.images.contains(name)
                    || old_pictures.contains(name),
                images_unknown,
                colour: match (colours.get(name), range.start(), range.end()) {
                    (Some(c), Some(start), Some(end)) => c.meaningful(start, end),
                    _ => false,
                },
                visible_sheets: visible.len(),
                markdown_longest_cell: None,
            },
        });
    }
    Ok(out)
}

fn merges<RS: std::io::Read + std::io::Seek>(wb: &mut Sheets<RS>, name: &str) -> Vec<Dimensions> {
    match wb {
        Sheets::Xlsx(x) => x.merge_cells_by_sheet_name(name).unwrap_or_default(),
        Sheets::Xls(x) => x.merge_cells_by_sheet_name(name).unwrap_or_default(),
        // The XLSB reader does not expose merged ranges; ODS is read by
        // `ods::merges`.
        _ => Vec::new(),
    }
}

fn docx_tables(path: &Path, file: &str) -> Result<Vec<Grid>> {
    let f = std::fs::File::open(path).with_context(|| file.to_string())?;
    let mut zip = zip::ZipArchive::new(f).with_context(|| file.to_string())?;
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .with_context(|| format!("{file}: no word/document.xml"))?
        .read_to_string(&mut xml)
        .with_context(|| file.to_string())?;
    Ok(docx::parse(&xml)
        .with_context(|| file.to_string())?
        .into_iter()
        .enumerate()
        .map(|(i, (rows, facts))| Grid {
            file: file.to_string(),
            name: format!("table {}", i + 1),
            rows,
            facts,
        })
        .collect())
}

/// The format name for the reason `images unknown (…)`: an XLS or XLSB
/// workbook that holds pictures, whose sheets calamine cannot tell.
fn images_unknown<RS: std::io::Read + std::io::Seek>(wb: &Sheets<RS>) -> Option<&'static str> {
    let format = match wb {
        Sheets::Xls(_) => "XLS",
        Sheets::Xlsb(_) => "XLSB",
        _ => return None,
    };
    has_pictures(wb.pictures()).then_some(format)
}

fn has_pictures(pictures: Option<Vec<(String, Vec<u8>)>>) -> bool {
    pictures.is_some_and(|p| !p.is_empty())
}

/// Pictures in the `ImData` record of an XLS file. Excel 97 and later store
/// pictures in `MsoDrawingGroup`, which calamine reads.
mod xls {
    use std::io::Read as _;
    use std::path::Path;

    const EOF: u16 = 0x000A;
    const IM_DATA: u16 = 0x007F;
    const BOUND_SHEET: u16 = 0x0085;
    const BOF: u16 = 0x0809;

    /// For each sheet in workbook order, whether it holds such a picture.
    /// `None` when the file cannot be read.
    pub fn old_pictures(path: &Path) -> Option<Vec<bool>> {
        let mut file = cfb::open(path).ok()?;
        // Excel 5 and 95 name the stream `Book`.
        let mut stream = file
            .open_stream("/Workbook")
            .or_else(|_| file.open_stream("/Book"))
            .ok()?;
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).ok()?;
        sheets(&bytes)
    }

    fn sheets(stream: &[u8]) -> Option<Vec<bool>> {
        let mut out = Vec::new();
        let mut at = 0;
        loop {
            let (kind, data) = record(stream, &mut at)?;
            match kind {
                EOF => return Some(out),
                BOUND_SHEET => {
                    let start = u32::from_le_bytes(data.get(..4)?.try_into().ok()?);
                    out.push(sheet(stream, start as usize)?);
                }
                _ => {}
            }
        }
    }

    /// Reads the sheet that starts at `at`. A chart in it has its own `BOF` and
    /// `EOF`, and an image inside is part of the chart.
    fn sheet(stream: &[u8], mut at: usize) -> Option<bool> {
        if record(stream, &mut at)?.0 != BOF {
            return None;
        }
        let mut depth = 1;
        let mut found = false;
        while depth > 0 {
            match record(stream, &mut at)?.0 {
                BOF => depth += 1,
                EOF => depth -= 1,
                IM_DATA if depth == 1 => found = true,
                _ => {}
            }
        }
        Some(found)
    }

    /// The type and data of the record at `at`, which moves to the next one.
    fn record<'a>(stream: &'a [u8], at: &mut usize) -> Option<(u16, &'a [u8])> {
        let head = stream.get(*at..)?.get(..4)?;
        let start = *at + 4;
        let end = start + usize::from(u16::from_le_bytes([head[2], head[3]]));
        *at = end;
        Some((
            u16::from_le_bytes([head[0], head[1]]),
            stream.get(start..end)?,
        ))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn rec(kind: u16, data: &[u8]) -> Vec<u8> {
            let len = data.len() as u16;
            [&kind.to_le_bytes(), &len.to_le_bytes(), data].concat()
        }

        /// A stream with one sheet for each entry of `sheets`, which holds the
        /// records between the `BOF` and `EOF` of the sheet.
        fn workbook(sheets: &[&[&[u8]]]) -> Vec<u8> {
            let (bof, eof) = (rec(BOF, &[]), rec(EOF, &[]));
            let mut start = bof.len() + 8 * sheets.len() + eof.len();
            let (mut globals, mut body) = (bof.clone(), Vec::new());
            for records in sheets {
                globals.extend(rec(BOUND_SHEET, &(start as u32).to_le_bytes()));
                let sheet = [&bof[..], &records.concat(), &eof].concat();
                start += sheet.len();
                body.extend(sheet);
            }
            [globals, eof, body].concat()
        }

        #[test]
        fn a_picture_counts_outside_a_chart_only() {
            let (bof, eof, image) = (rec(BOF, &[]), rec(EOF, &[]), rec(IM_DATA, &[1, 2, 3]));
            let chart = &[&bof[..], &image, &eof].concat()[..];
            let nested = &[&bof[..], chart, &image, &eof].concat()[..];
            let image = &image[..];
            for (records, found) in [
                (&[][..], false),
                (&[image], true),
                (&[image, image], true),
                (&[chart], false),
                (&[nested], false),
                (&[chart, image], true),
                (&[image, chart], true),
            ] {
                assert_eq!(sheets(&workbook(&[records])), Some(vec![found]));
            }
        }

        #[test]
        fn a_picture_marks_only_its_own_sheet() {
            let image = rec(IM_DATA, &[1, 2, 3]);
            let stream = workbook(&[&[], &[&image], &[]]);
            assert_eq!(sheets(&stream), Some(vec![false, true, false]));
        }

        #[test]
        fn a_damaged_stream_gives_no_answer() {
            let good = workbook(&[&[&rec(IM_DATA, &[1, 2, 3])]]);
            for len in 0..good.len() {
                assert_eq!(sheets(&good[..len]), None, "{len} bytes");
            }
            for start in [4u32, 0xFFFF_FFFF] {
                let mut bad = good.clone();
                bad[8..12].copy_from_slice(&start.to_le_bytes());
                assert_eq!(sheets(&bad), None, "sheet at {start}");
            }
        }

        #[test]
        fn a_file_that_is_not_a_compound_file_gives_no_answer() {
            let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
            assert_eq!(old_pictures(&file), None);
        }
    }
}

mod ods {
    use anyhow::Result;
    use calamine::Dimensions;
    use quick_xml::events::Event;
    use quick_xml::Reader;
    use std::collections::{HashMap, HashSet};
    use std::io::Read as _;
    use std::path::Path;

    fn number(e: &quick_xml::events::BytesStart, key: &str) -> u32 {
        e.attributes()
            .flatten()
            .find(|a| a.key.as_ref() == key)
            .and_then(|a| a.value.parse().ok())
            .unwrap_or(1)
    }

    /// What `content.xml` of an ODS file says about each sheet, keyed by
    /// sheet name.
    #[derive(Debug, Default)]
    pub struct Content {
        /// Merged ranges (`table:number-rows-spanned` and
        /// `table:number-columns-spanned`), in the same absolute positions
        /// calamine uses.
        pub merges: HashMap<String, Vec<Dimensions>>,
        /// Sheets that hold a picture: a `draw:frame` with a `draw:image` and
        /// no embedded object. A chart or OLE object (`draw:object`,
        /// `draw:object-ole`) keeps its preview in a `draw:image` and is not
        /// a picture, as in XLSX.
        pub images: HashSet<String>,
    }

    /// Reads merged ranges and pictures of each sheet from `content.xml`.
    pub fn content(path: &Path) -> Result<Content> {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?)?;
        let mut xml = String::new();
        zip.by_name("content.xml")?.read_to_string(&mut xml)?;
        parse(&xml)
    }

    fn parse(xml: &str) -> Result<Content> {
        let mut reader = Reader::from_str(xml);
        let mut out = Content::default();
        let mut sheet: Option<String> = None;
        let (mut row, mut col, mut row_repeat) = (0u32, 0u32, 1u32);
        // One entry per open `draw:frame`: (holds an image, holds an object).
        let mut frames: Vec<(bool, bool)> = Vec::new();
        loop {
            let event = reader.read_event()?;
            let empty = matches!(event, Event::Empty(_));
            match event {
                Event::Eof => break,
                Event::Start(e) | Event::Empty(e) => match e.name().as_ref() {
                    "table:table" => {
                        sheet = Some(
                            e.attributes()
                                .flatten()
                                .find(|a| a.key.as_ref() == "table:name")
                                .map(|a| {
                                    let raw = a.value.into_owned();
                                    quick_xml::escape::unescape(&raw)
                                        .map_or_else(|_| raw.clone(), |v| v.into_owned())
                                })
                                .unwrap_or_default(),
                        );
                        row = 0;
                        frames.clear();
                        if empty {
                            sheet = None;
                        }
                    }
                    "table:table-row" => {
                        col = 0;
                        row_repeat = number(&e, "table:number-rows-repeated");
                        if empty {
                            row = row.saturating_add(row_repeat);
                        }
                    }
                    name @ ("table:table-cell" | "table:covered-table-cell") => {
                        if name == "table:table-cell" {
                            let rows = number(&e, "table:number-rows-spanned");
                            let cols = number(&e, "table:number-columns-spanned");
                            if rows > 1 || cols > 1 {
                                out.merges
                                    .entry(sheet.clone().unwrap_or_default())
                                    .or_default()
                                    .push(Dimensions::new(
                                        (row, col),
                                        (
                                            row.saturating_add(rows - 1),
                                            col.saturating_add(cols - 1),
                                        ),
                                    ));
                            }
                        }
                        col = col.saturating_add(number(&e, "table:number-columns-repeated"));
                    }
                    "draw:frame" if !empty => frames.push((false, false)),
                    "draw:image" => match (frames.last_mut(), &sheet) {
                        (Some(f), _) => f.0 = true,
                        (None, Some(s)) => {
                            out.images.insert(s.clone());
                        }
                        (None, None) => {}
                    },
                    "draw:object" | "draw:object-ole" => {
                        if let Some(f) = frames.last_mut() {
                            f.1 = true;
                        }
                    }
                    _ => {}
                },
                Event::End(e) => match e.name().as_ref() {
                    "table:table-row" => row = row.saturating_add(row_repeat),
                    "table:table" => {
                        sheet = None;
                        frames.clear();
                    }
                    "draw:frame" => {
                        if let (Some((true, false)), Some(s)) = (frames.pop(), &sheet) {
                            out.images.insert(s.clone());
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        Ok(out)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn images(body: &str) -> Vec<String> {
            let mut v: Vec<String> = parse(body).unwrap().images.into_iter().collect();
            v.sort();
            v
        }

        #[test]
        fn a_picture_marks_only_its_own_sheet() {
            let xml = r#"<office:spreadsheet>
                <table:table table:name="A"><table:table-row><table:table-cell/></table:table-row></table:table>
                <table:table table:name="B"><table:shapes><draw:frame><draw:image xlink:href="Pictures/p.png"/></draw:frame></table:shapes>
                <table:table-row><table:table-cell><draw:frame><draw:image xlink:href="Pictures/q.png"><text:p/></draw:image></draw:frame></table:table-cell></table:table-row></table:table>
                </office:spreadsheet>"#;
            assert_eq!(images(xml), ["B"]);
        }

        #[test]
        fn a_chart_preview_is_not_a_picture() {
            let xml = r#"<table:table table:name="A"><table:shapes><draw:frame><draw:object xlink:href="./Object 1"/><draw:image xlink:href="./ObjectReplacements/Object 1"/></draw:frame></table:shapes></table:table>"#;
            assert!(images(xml).is_empty());
        }

        #[test]
        fn merges_are_still_read() {
            let xml = r#"<table:table table:name="A"><table:table-row><table:table-cell table:number-columns-spanned="2"/></table:table-row></table:table>"#;
            let c = parse(xml).unwrap();
            assert_eq!(c.merges["A"], [Dimensions::new((0, 0), (0, 1))]);
            assert!(c.images.is_empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn excel(value: f64, kind: calamine::ExcelDateTimeType, is_1904: bool) -> String {
        cell_text(&Data::DateTime(calamine::ExcelDateTime::new(
            value, kind, is_1904,
        )))
    }

    #[test]
    fn excel_durations_are_hours_minutes_and_seconds() {
        for (value, text) in [
            (0.0, "00:00:00"),
            (0.0625, "01:30:00"),
            (2.0, "48:00:00"),
            (10.632060185185185, "255:10:10"),
            (1.2345 / 86400.0, "00:00:01.235"),
            (0.005 / 86400.0, "00:00:00.005"),
            (59.9999 / 86400.0, "00:01:00"),
            (0.9999999999, "24:00:00"),
            (-0.0625, "-01:30:00"),
        ] {
            let kind = calamine::ExcelDateTimeType::TimeDelta;
            assert_eq!(excel(value, kind, false), text, "{value}");
        }
    }

    #[test]
    fn excel_times_of_day_have_no_date() {
        for is_1904 in [false, true] {
            for (value, text) in [
                (0.0, "00:00:00"),
                (8.5 / 24.0, "08:30:00"),
                (1.2341 / 86400.0, "00:00:01.234"),
                (86399.0 / 86400.0, "23:59:59"),
                (86399.5 / 86400.0, "23:59:59.500"),
                // Rounds to midnight.
                (0.9999999999, "00:00:00"),
            ] {
                let kind = calamine::ExcelDateTimeType::DateTime;
                assert_eq!(excel(value, kind, is_1904), text, "{value} {is_1904}");
            }
        }
        let kind = calamine::ExcelDateTimeType::DateTime;
        // 1 is the first day of the 1900 date system.
        assert_eq!(excel(1.0, kind, false), "1900-01-01");
        assert_eq!(excel(1.5, kind, false), "1900-01-01 12:00:00");
        assert_eq!(excel(-0.5, kind, false), "1899-12-30 12:00:00");
        assert_eq!(excel(1.0, kind, true), "1904-01-02");
        assert_eq!(excel(44197.0, kind, false), "2021-01-01");
        assert_eq!(excel(44197.5, kind, false), "2021-01-01 12:00:00");
    }

    #[test]
    fn iso_dates_at_midnight_have_no_time() {
        for (iso, text) in [
            ("2021-01-01", "2021-01-01"),
            ("2021-01-01T00:00:00", "2021-01-01"),
            ("2021-01-01T10:20:30", "2021-01-01 10:20:30"),
        ] {
            assert_eq!(cell_text(&Data::DateTimeIso(iso.into())), text, "{iso}");
        }
    }

    #[test]
    fn iso_durations_are_hours_minutes_and_seconds() {
        for (iso, text) in [
            ("PT08H30M00S", "08:30:00"),
            ("PT255H10M10S", "255:10:10"),
            ("P2DT1H", "49:00:00"),
            ("PT90M", "01:30:00"),
            ("PT10H10M10.123456S", "10:10:10.123"),
            ("PT10.1236S", "00:00:10.124"),
            ("-PT1H30M", "-01:30:00"),
            // Not a duration in days and smaller units: kept as it is.
            ("P1Y", "P1Y"),
            ("PT", "PT"),
            ("P1H", "P1H"),
            ("PT1", "PT1"),
            ("PT1H30", "PT1H30"),
            ("P1DT1", "P1DT1"),
            ("PT-1H", "PT-1H"),
            ("PT+1H", "PT+1H"),
            ("text", "text"),
        ] {
            assert_eq!(cell_text(&Data::DurationIso(iso.into())), text, "{iso}");
        }
    }

    #[test]
    fn only_a_workbook_with_pictures_has_images_unknown() {
        assert!(!has_pictures(None));
        assert!(!has_pictures(Some(Vec::new())));
        assert!(has_pictures(Some(vec![("png".into(), vec![0])])));
    }

    #[test]
    fn markdown_cells_are_unescaped_and_br_becomes_a_newline() {
        let t = markdown::tables("| a |\n|---|\n| \\<v\\> \\*r\\* a\\\\b \\q 1<br>2 \\<br> |\n")
            .pop()
            .unwrap();
        let g = markdown_grid("f.md", t);
        assert_eq!(g.rows[1], ["<v> *r* a\\b \\q 1\n2 <br>"]);
    }
}

mod docx {
    use crate::table::Facts;
    use anyhow::Result;
    use quick_xml::events::Event;
    use quick_xml::Reader;

    type Table = (Vec<Vec<String>>, Facts);

    fn attr(e: &quick_xml::events::BytesStart, key: &str) -> Option<String> {
        e.attributes()
            .flatten()
            .find(|a| a.key.as_ref() == key)
            .map(|a| a.value.into_owned())
    }

    /// Returns the top-level tables of a DOCX `document.xml`. Nested tables
    /// add their text to the enclosing cell.
    pub fn parse(xml: &str) -> Result<Vec<Table>> {
        let mut reader = Reader::from_str(xml);
        let mut out = Vec::new();
        let mut depth = 0usize;
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut facts = Facts::default();
        let mut cell = String::new();
        let mut in_text = false;
        let mut span = 1usize;
        let mut vmerge_continue = false;
        let mut cell_starts_par = true;
        loop {
            let event = reader.read_event()?;
            let empty = matches!(event, Event::Empty(_));
            match event {
                Event::Eof => break,
                Event::Start(e) | Event::Empty(e) if depth > 0 || e.name().as_ref() == "w:tbl" => {
                    match e.name().as_ref() {
                        "w:tbl" => {
                            depth += 1;
                            if depth == 1 {
                                rows.clear();
                                facts = Facts {
                                    visible_sheets: 1,
                                    ..Facts::default()
                                };
                            }
                        }
                        "w:tr" if depth == 1 => rows.push(Vec::new()),
                        "w:tc" if depth == 1 => {
                            cell.clear();
                            span = 1;
                            vmerge_continue = false;
                            cell_starts_par = true;
                        }
                        "w:gridSpan" if depth == 1 => {
                            span = attr(&e, "w:val").and_then(|v| v.parse().ok()).unwrap_or(1);
                        }
                        "w:vMerge" if depth == 1 => {
                            vmerge_continue = attr(&e, "w:val").as_deref() != Some("restart");
                        }
                        "w:p" => {
                            if !cell_starts_par {
                                cell.push('\n');
                            }
                            cell_starts_par = false;
                        }
                        "w:t" if !empty => in_text = true,
                        "w:br" => cell.push('\n'),
                        // A tab stop definition in `w:tabs` has `w:val`; a tab
                        // character in a run does not.
                        "w:tab" if attr(&e, "w:val").is_none() => cell.push('\t'),
                        "w:drawing" | "w:pict" => facts.images = true,
                        _ => {}
                    }
                }
                Event::Text(t) if in_text && depth > 0 => {
                    cell.push_str(&t);
                }
                Event::GeneralRef(r) if in_text && depth > 0 => {
                    let name: &str = &r;
                    if let Some(c) = r.resolve_char_ref()? {
                        cell.push(c);
                    } else if let Some(s) = quick_xml::escape::resolve_predefined_entity(name) {
                        cell.push_str(s);
                    }
                }
                Event::End(e) if depth > 0 => match e.name().as_ref() {
                    "w:t" => in_text = false,
                    "w:tc" if depth == 1 => {
                        let row_index = rows.len() - 1;
                        let row = rows.last_mut().expect("w:tc inside w:tr");
                        let col = row.len();
                        let text = cell.trim().to_string();
                        if span > 1 && row_index > 0 {
                            facts.data_merges = true;
                        }
                        if vmerge_continue {
                            facts.data_merges = true;
                        }
                        for _ in 0..span {
                            row.push(text.clone());
                        }
                        if vmerge_continue {
                            // Repeat the value from the cell above.
                            let above = rows
                                .get(row_index.wrapping_sub(1))
                                .and_then(|r| r.get(col))
                                .cloned()
                                .unwrap_or_default();
                            let row = rows.last_mut().expect("row");
                            for c in row.iter_mut().skip(col).take(span) {
                                c.clone_from(&above);
                            }
                        }
                    }
                    "w:tbl" => {
                        depth -= 1;
                        if depth == 0 {
                            out.push((std::mem::take(&mut rows), std::mem::take(&mut facts)));
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        Ok(out)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reads_cells_spans_and_entities() {
            let xml = r#"<w:document><w:body><w:p/><w:tbl>
                <w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>H</w:t></w:r></w:p></w:tc></w:tr>
                <w:tr><w:tc><w:p><w:r><w:t>a &amp; b</w:t></w:r></w:p><w:p><w:r><w:t>c</w:t></w:r></w:p></w:tc>
                      <w:tc><w:p><w:r><w:t>d</w:t></w:r></w:p></w:tc></w:tr>
                </w:tbl></w:body></w:document>"#;
            let t = parse(xml).unwrap();
            assert_eq!(t.len(), 1);
            assert_eq!(t[0].0, [vec!["H", "H"], vec!["a & b\nc", "d"]]);
            assert!(!t[0].1.data_merges);
        }

        #[test]
        fn breaks_tabs_and_empty_text() {
            let xml = r#"<w:tbl>
                <w:tr><w:tc><w:p><w:pPr><w:tabs><w:tab w:val="left" w:pos="720"/></w:tabs></w:pPr><w:r><w:t>h</w:t></w:r></w:p></w:tc></w:tr>
                <w:tr><w:tc><w:p><w:r><w:t>first</w:t><w:br/><w:t>second</w:t><w:tab/><w:t>third</w:t><w:t/></w:r>junk</w:p></w:tc></w:tr>
                </w:tbl>"#;
            let t = parse(xml).unwrap();
            assert_eq!(t[0].0, [vec!["h"], vec!["first\nsecond\tthird"]]);
        }

        #[test]
        fn horizontal_merge_in_a_body_row_is_a_data_merge() {
            let xml = r#"<w:tbl>
                <w:tr><w:tc><w:p/></w:tc><w:tc><w:p/></w:tc></w:tr>
                <w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>x</w:t></w:r></w:p></w:tc></w:tr>
                </w:tbl>"#;
            let t = parse(xml).unwrap();
            assert_eq!(t[0].0[1], ["x", "x"]);
            assert!(t[0].1.data_merges);
        }

        #[test]
        fn drawing_marks_images() {
            let xml =
                r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:drawing/></w:r></w:p></w:tc></w:tr></w:tbl>"#;
            assert!(parse(xml).unwrap()[0].1.images);
        }

        #[test]
        fn vertical_merge_is_a_data_merge() {
            let xml = r#"<w:tbl>
                <w:tr><w:tc><w:p><w:r><w:t>h</w:t></w:r></w:p></w:tc></w:tr>
                <w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p><w:r><w:t>x</w:t></w:r></w:p></w:tc></w:tr>
                <w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc></w:tr>
                </w:tbl>"#;
            let t = parse(xml).unwrap();
            assert_eq!(t[0].0, [vec!["h"], vec!["x"], vec!["x"]]);
            assert!(t[0].1.data_merges);
        }
    }
}
