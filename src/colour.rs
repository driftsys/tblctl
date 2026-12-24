//! Decides whether cell colour carries meaning.
//!
//! With 4 or more data rows, colour is decorative when every data cell's
//! colour depends only on its column and the parity of its row, and the two
//! parities differ in every column (row bands) or in none (column colours).
//! With 2 or 3 data rows, cells are compared by column only. With 1 data row,
//! any data cell whose colour differs from the colour of style 0 is meaningful.

use anyhow::{Context, Result};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::HashMap;
use std::io::Read as _;
use std::path::Path;

/// Cell colour as (fill, font). Each value is the colour as written in the
/// file: every attribute that identifies it (`rgb`, `theme`, `tint`,
/// `indexed`, `auto`), for example `rgb=FFFF0000` or `theme=4 tint=0.4`. A
/// fill whose `patternType` is not `none` and that has no `fgColor` is written
/// as the sentinel `default`. A gradient fill is `gradient` and the colours of
/// its stops. An automatic font colour is `None`.
/// Values are compared as strings and no theme is resolved.
pub type Colour = (Option<String>, Option<String>);

/// A `Colour` borrowed from the cell styles.
type ColourRef<'a> = (Option<&'a str>, Option<&'a str>);

/// Returns `true` when the data cells carry colour that is not decoration.
/// Each item is (row, col, colour), where `C::default()` means no colour.
///
/// With 4 or more data rows, colour is decorative when it depends only on the
/// column and the parity of the row, and the two parities differ in every
/// column or in none. A row band covers the whole row, so colour that
/// alternates in some columns only is meaningful. With fewer than 4 data rows,
/// row parity is not evidence of banding, so cells are compared by column
/// only. With exactly 1 data row, any coloured cell makes it meaningful.
pub fn varies<C: PartialEq + Default>(cells: &[(u32, u32, C)]) -> bool {
    let mut rows: Vec<u32> = cells.iter().map(|(row, _, _)| *row).collect();
    rows.sort_unstable();
    rows.dedup();
    if rows.len() == 1 {
        return cells.iter().any(|(_, _, colour)| *colour != C::default());
    }
    let banded = rows.len() >= 4;
    let mut seen: HashMap<(u32, u32), &C> = HashMap::new();
    for (row, col, colour) in cells {
        let key = (*col, if banded { row % 2 } else { 0 });
        match seen.get(&key) {
            Some(first) if *first != colour => return true,
            Some(_) => {}
            None => {
                seen.insert(key, colour);
            }
        }
    }
    let differs = |(col, _): &(u32, u32)| seen.get(&(*col, 0)) != seen.get(&(*col, 1));
    banded && seen.keys().any(differs) && !seen.keys().all(differs)
}

/// Rectangle of zero-based cells: (first row, first col, last row, last col).
type Area = (u32, u32, u32, u32);

/// Font colours that mark a link rather than meaning: the theme's hyperlink
/// and followed-hyperlink colours (`hlink`, `folHlink`).
const THEME_LINK_FONTS: [&str; 2] = ["theme=10", "theme=11"];

/// Colour facts of `xl/styles.xml`.
#[derive(Clone, Default)]
struct Styles {
    /// Colour of each cell style index (`cellXfs` order).
    colours: Vec<Colour>,
    /// Whether each cell style index is based on the built-in Hyperlink or
    /// Followed Hyperlink cell style (`builtinId` 8 or 9).
    links: Vec<bool>,
    /// Font colours of a link: the theme link colours and the font colour of
    /// the built-in Hyperlink and Followed Hyperlink cell styles.
    link_fonts: Vec<String>,
}

/// Colour facts of one sheet: enough to resolve the colour of any cell.
pub struct SheetColour {
    /// Colour and link facts of the cell styles.
    styles: Styles,
    /// Style index of each cell present in the sheet XML.
    cells: HashMap<(u32, u32), usize>,
    /// Style index of each row with `customFormat`.
    rows: HashMap<u32, usize>,
    /// Column ranges (first, last, style index), zero-based.
    cols: Vec<(u32, u32, usize)>,
    /// Ranges covered by conditional formatting.
    conditional: Vec<Area>,
    /// Ranges of the sheet's `<hyperlink>` elements.
    hyperlinks: Vec<Area>,
    /// Cell and font colour of the coloured parts of a text (rich text).
    runs: Vec<(u32, u32, String)>,
}

impl SheetColour {
    fn colour_of(&self, style: usize) -> ColourRef<'_> {
        self.styles
            .colours
            .get(style)
            .map(|(fill, font)| (fill.as_deref(), font.as_deref()))
            .unwrap_or_default()
    }

    /// Colour of one cell.
    #[cfg(test)]
    fn cell_colour(&self, row: u32, col: u32) -> ColourRef<'_> {
        self.colour_of(self.cell_style(row, col))
    }

    /// Style index of one cell. A `<c>` element without `s` uses style 0. A
    /// cell with no `<c>` element uses its row style (with `customFormat`),
    /// else its column style, else style 0.
    fn cell_style(&self, row: u32, col: u32) -> usize {
        self.cells
            .get(&(row, col))
            .or_else(|| self.rows.get(&row))
            .copied()
            .or_else(|| {
                self.cols
                    .iter()
                    .find(|(a, b, _)| (*a..=*b).contains(&col))
                    .map(|(_, _, s)| *s)
            })
            .unwrap_or(0)
    }

    /// Colour of one data cell as the rule compares it. A link cell (inside
    /// a `<hyperlink>` range, or with a style based on the built-in
    /// Hyperlink cell style) whose font colour is a link colour takes the
    /// font colour of style 0; its fill is kept. A link cell with any other
    /// font colour keeps it.
    fn data_colour(&self, row: u32, col: u32) -> ColourRef<'_> {
        let style = self.cell_style(row, col);
        let (fill, font) = self.colour_of(style);
        let link_font = font.is_some_and(|f| self.styles.link_fonts.iter().any(|l| l == f));
        // Can search every hyperlink range, so it runs only for a link colour.
        let link = || {
            self.styles.links.get(style).copied().unwrap_or(false)
                || self
                    .hyperlinks
                    .iter()
                    .any(|&(r0, c0, r1, c1)| (r0..=r1).contains(&row) && (c0..=c1).contains(&col))
        };
        if link_font && link() {
            (fill, self.colour_of(0).1)
        } else {
            (fill, font)
        }
    }

    /// Returns `true` when the data cells carry meaningful colour. `start`
    /// and `end` are the zero-based (row, col) corners of the used range;
    /// row `start.0` is the header. Colour is meaningful when a
    /// conditional-format range overlaps a data cell, a part of the text of a
    /// data cell has its own colour, or `varies` is true.
    /// Cells with the colour of style 0 are treated as uncoloured, and so is
    /// the link font colour of a link cell (see `data_colour`).
    pub fn meaningful(&self, start: (u32, u32), end: (u32, u32)) -> bool {
        let first_row = start.0.saturating_add(1);
        if first_row > end.0 {
            return false;
        }
        let overlaps = self.conditional.iter().any(|&(r0, c0, r1, c1)| {
            r0 <= end.0 && r1 >= first_row && c0 <= end.1 && c1 >= start.1
        });
        if overlaps {
            return true;
        }
        // A part of a text can repeat the colour of the default font or of its
        // cell. Any other colour marks that part.
        let marked = self.runs.iter().any(|(row, col, colour)| {
            let same = |style| self.colour_of(style).1 == Some(colour.as_str());
            (first_row..=end.0).contains(row)
                && (start.1..=end.1).contains(col)
                && !same(0)
                && !same(self.cell_style(*row, *col))
        });
        if marked {
            return true;
        }
        // The colour of style 0 is the workbook default (writers such as
        // Excel give the default font an explicit theme colour), so a cell
        // with that colour counts as having none.
        let plain = self.colour_of(0);
        let mut cells = Vec::new();
        for row in first_row..=end.0 {
            for col in start.1..=end.1 {
                let colour = self.data_colour(row, col);
                let colour = if colour == plain {
                    (None, None)
                } else {
                    colour
                };
                cells.push((row, col, colour));
            }
        }
        varies(&cells)
    }
}

fn attr(e: &BytesStart, key: &str) -> Option<String> {
    attr_by(e, |k| k == key)
}

/// Like `attr`, but matches the attribute name without its namespace prefix.
fn attr_local(e: &BytesStart, key: &str) -> Option<String> {
    attr_by(e, |k| k.rsplit(':').next() == Some(key))
}

fn attr_by(e: &BytesStart, matches: impl Fn(&str) -> bool) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| matches(a.key.as_ref()))
        .map(|a| {
            let raw = a.value.into_owned();
            quick_xml::escape::unescape(&raw).map_or_else(|_| raw.clone(), |v| v.into_owned())
        })
}

/// Encodes a `color`, `fgColor` or `bgColor` element as a string holding
/// each attribute that identifies the colour.
fn colour_text(e: &BytesStart) -> String {
    ["rgb", "theme", "tint", "indexed", "auto"]
        .iter()
        .filter_map(|k| attr(e, k).map(|v| format!("{k}={v}")))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The colour of a font `color` element, `None` for the automatic colour.
fn font_colour(e: &BytesStart) -> Option<String> {
    (!matches!(attr(e, "auto").as_deref(), Some("1" | "true"))).then(|| colour_text(e))
}

/// Reads `xl/sharedStrings.xml` into the font colours of the runs of each
/// string, each colour once.
fn shared_runs(xml: &str) -> Result<Vec<Vec<String>>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    // Only a run with properties (`rPr`) can have a colour.
    if !xml.contains("rPr") {
        return Ok(out);
    }
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event()? {
            Event::Eof => return Ok(out),
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                "si" => out.push(Vec::new()),
                "color" => {
                    if let (Some(last), Some(colour)) = (out.last_mut(), font_colour(&e)) {
                        if !last.contains(&colour) {
                            last.push(colour);
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
}

/// Reads a part of the package as text, `None` when it does not exist.
///
/// The part is the one that `calamine` reads: the last whose name, with `/`
/// for `\`, is `name` without regard to case, else the one named exactly
/// `name`.
fn zip_text<R: std::io::Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
) -> Result<Option<String>> {
    let found = zip
        .file_names()
        .filter_map(|n| n.ok())
        .filter(|n| n.replace('\\', "/").eq_ignore_ascii_case(name))
        .last()
        .map_or_else(|| name.to_string(), |n| n.into_owned());
    match zip.by_name(&found) {
        Ok(mut f) => {
            let mut xml = String::new();
            f.read_to_string(&mut xml)
                .with_context(|| name.to_string())?;
            Ok(Some(xml))
        }
        Err(zip::result::ZipError::FileNotFound) => Ok(None),
        Err(e) => Err(e).with_context(|| name.to_string()),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Section {
    None,
    Fonts,
    Fills,
    CellStyleXfs,
    CellXfs,
}

/// Reads `xl/styles.xml` into one `Colour` per `cellXfs` entry, with the
/// link facts of each entry.
fn styles(xml: &str) -> Result<Styles> {
    let mut reader = Reader::from_str(xml);
    let mut section = Section::None;
    let mut fonts: Vec<Option<String>> = Vec::new();
    let mut fills: Vec<Option<String>> = Vec::new();
    let mut xfs: Vec<(usize, usize, Option<usize>)> = Vec::new();
    // Font of each `cellStyleXfs` entry, and the entries that the built-in
    // Hyperlink and Followed Hyperlink cell styles name.
    let mut style_fonts: Vec<usize> = Vec::new();
    let mut link_style_xfs: Vec<usize> = Vec::new();
    let mut filled = false;
    loop {
        let event = reader.read_event()?;
        match event {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                "fonts" => section = Section::Fonts,
                "fills" => section = Section::Fills,
                "cellStyleXfs" => section = Section::CellStyleXfs,
                "cellXfs" => section = Section::CellXfs,
                "font" if section == Section::Fonts => fonts.push(None),
                "fill" if section == Section::Fills => {
                    fills.push(None);
                    filled = false;
                }
                "color" if section == Section::Fonts => {
                    if let (Some(last), Some(colour)) = (fonts.last_mut(), font_colour(&e)) {
                        *last = Some(colour);
                    }
                }
                "patternFill" if section == Section::Fills => {
                    filled = !matches!(attr(&e, "patternType").as_deref(), None | Some("none"));
                    if filled {
                        if let Some(last) = fills.last_mut() {
                            *last = Some("default".to_string());
                        }
                    }
                }
                "gradientFill" if section == Section::Fills => {
                    if let Some(last) = fills.last_mut() {
                        *last = Some("gradient".to_string());
                    }
                }
                // In a fill, only a gradient stop has a `color` element.
                "color" if section == Section::Fills => {
                    if let Some(Some(last)) = fills.last_mut() {
                        last.push(' ');
                        last.push_str(&colour_text(&e));
                    }
                }
                "fgColor" if section == Section::Fills && filled => {
                    if let Some(last) = fills.last_mut() {
                        *last = Some(colour_text(&e));
                    }
                }
                "xf" if section == Section::CellStyleXfs => {
                    style_fonts.push(attr(&e, "fontId").and_then(|v| v.parse().ok()).unwrap_or(0));
                }
                "xf" if section == Section::CellXfs => {
                    let id = |k: &str| attr(&e, k).and_then(|v| v.parse().ok());
                    xfs.push((
                        id("fillId").unwrap_or(0),
                        id("fontId").unwrap_or(0),
                        id("xfId"),
                    ));
                }
                "cellStyle" if matches!(attr(&e, "builtinId").as_deref(), Some("8" | "9")) => {
                    if let Some(xf) = attr(&e, "xfId").and_then(|v| v.parse().ok()) {
                        link_style_xfs.push(xf);
                    }
                }
                _ => {}
            },
            Event::End(e)
                if matches!(
                    e.local_name().as_ref(),
                    "fonts" | "fills" | "cellStyleXfs" | "cellXfs"
                ) =>
            {
                section = Section::None;
            }
            _ => {}
        }
    }
    let mut link_fonts: Vec<String> = THEME_LINK_FONTS.map(String::from).to_vec();
    link_fonts.extend(
        link_style_xfs
            .iter()
            .filter_map(|&xf| style_fonts.get(xf))
            .filter_map(|&font| fonts.get(font).cloned().flatten()),
    );
    Ok(Styles {
        links: xfs
            .iter()
            .map(|(_, _, xf)| xf.is_some_and(|xf| link_style_xfs.contains(&xf)))
            .collect(),
        colours: xfs
            .into_iter()
            .map(|(fill, font, _)| {
                (
                    fills.get(fill).cloned().flatten(),
                    fonts.get(font).cloned().flatten(),
                )
            })
            .collect(),
        link_fonts,
    })
}

/// Parses `A1` into zero-based (row, col). A column-only reference (`A`)
/// has no row; a row-only reference (`1`) has no column.
fn parse_ref(text: &str) -> Option<(Option<u32>, Option<u32>)> {
    let letters = text.chars().take_while(|c| c.is_ascii_alphabetic()).count();
    let (l, d) = text.split_at(letters);
    if (l.is_empty() && d.is_empty()) || !d.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let col = (!l.is_empty()).then(|| {
        l.to_ascii_uppercase().bytes().fold(0u32, |n, b| {
            n.saturating_mul(26).saturating_add(u32::from(b - b'A' + 1))
        }) - 1
    });
    let row = if d.is_empty() {
        None
    } else {
        Some(d.parse::<u32>().ok()?.checked_sub(1)?)
    };
    Some((row, col))
}

/// Parses a `sqref` such as `A1:A1 B3` into areas.
fn parse_sqref(sqref: &str) -> Vec<Area> {
    sqref
        .split_whitespace()
        .filter_map(|part| {
            let (a, b) = part.split_once(':').unwrap_or((part, part));
            let (ar, ac) = parse_ref(a)?;
            let (br, bc) = parse_ref(b)?;
            Some((
                ar.unwrap_or(0),
                ac.unwrap_or(0),
                br.unwrap_or(u32::MAX),
                bc.unwrap_or(u32::MAX),
            ))
        })
        .collect()
}

fn sheet_colour(xml: &str, styles: &Styles, strings: &[Vec<String>]) -> Result<SheetColour> {
    let mut reader = Reader::from_str(xml);
    let mut out = SheetColour {
        styles: styles.clone(),
        cells: HashMap::new(),
        rows: HashMap::new(),
        cols: Vec::new(),
        conditional: Vec::new(),
        hyperlinks: Vec::new(),
        runs: Vec::new(),
    };
    // Position of the next row or cell without `r`, numbered as `calamine`
    // numbers it, so that colour and text land on the same cell.
    let (mut row, mut col) = (0u32, 0u32);
    let mut conditional = false;
    // The current cell, whether its value is the index of a shared string, and
    // whether the reader is inside its inline string.
    let (mut cell, mut shared, mut inline) = ((0, 0), false, false);
    loop {
        let event = reader.read_event()?;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => {
                let num = |k: &str| attr(&e, k).and_then(|v| v.parse::<u32>().ok());
                match e.local_name().as_ref() {
                    "col" => {
                        if let (Some(min), Some(max), Some(style)) =
                            (num("min"), num("max"), num("style"))
                        {
                            out.cols.push((
                                min.saturating_sub(1),
                                max.saturating_sub(1),
                                style as usize,
                            ));
                        }
                    }
                    "row" => {
                        row = num("r").map_or(row, |r| r.saturating_sub(1));
                        col = 0;
                        let custom =
                            matches!(attr(&e, "customFormat").as_deref(), Some("1" | "true"));
                        if let (true, Some(s)) = (custom, num("s")) {
                            out.rows.insert(row, s as usize);
                        }
                        if empty {
                            row = row.saturating_add(1);
                        }
                    }
                    "c" => {
                        let (r, c) = match attr(&e, "r").as_deref().and_then(parse_ref) {
                            Some((Some(r), Some(c))) => (r, c),
                            _ => (row, col),
                        };
                        out.cells.insert((r, c), num("s").unwrap_or(0) as usize);
                        cell = (r, c);
                        shared = attr(&e, "t").as_deref() == Some("s");
                        col = c.saturating_add(1);
                    }
                    "v" if shared && !empty && !strings.is_empty() => {
                        let index = reader.read_text(e.name())?.trim().parse::<usize>();
                        for colour in index
                            .ok()
                            .and_then(|i| strings.get(i))
                            .into_iter()
                            .flatten()
                        {
                            out.runs.push((cell.0, cell.1, colour.clone()));
                        }
                    }
                    "is" => inline = !empty,
                    "color" if inline => {
                        out.runs
                            .extend(font_colour(&e).map(|c| (cell.0, cell.1, c)));
                    }
                    "conditionalFormatting" => {
                        conditional = !empty;
                        if let Some(sqref) = attr(&e, "sqref") {
                            out.conditional.extend(parse_sqref(&sqref));
                        }
                    }
                    // A `ref` may be a range.
                    "hyperlink" => {
                        if let Some(r) = attr(&e, "ref") {
                            out.hyperlinks.extend(parse_sqref(&r));
                        }
                    }
                    // The Excel 2010 form (`x14` in `extLst`) holds the range
                    // in a child element instead of an attribute.
                    "sqref" if conditional && !empty => {
                        let text = reader.read_text(e.name())?;
                        out.conditional.extend(parse_sqref(&text));
                    }
                    _ => {}
                }
            }
            Event::End(e) => match e.local_name().as_ref() {
                "row" => row = row.saturating_add(1),
                "conditionalFormatting" => conditional = false,
                "is" => inline = false,
                _ => {}
            },
            _ => {}
        }
    }
    Ok(out)
}

/// Resolves a relationship target to a path inside the zip.
fn part_path(target: &str) -> String {
    match target.strip_prefix('/') {
        Some(abs) => abs.to_string(),
        None => format!("xl/{target}"),
    }
}

/// Colour facts of each sheet of an XLSX or XLSM file, keyed by sheet name,
/// read from the styles part, the shared strings, the workbook and the sheet
/// parts.
///
/// Colour is extra information: a part that is missing or cannot be parsed
/// never makes the file unreadable. The map is empty when the zip cannot be
/// opened, when the styles part exists but cannot be read or parsed, or when
/// the workbook or relationships part is missing, unreadable or not
/// parseable. A missing styles part is not an error: reading continues with
/// no styles, and conditional formats are still read. Without readable shared
/// strings, only the colour of a part of a shared text is not seen. A sheet
/// whose relationship is missing, whose part is missing or cannot be read as
/// text, or whose XML cannot be parsed has no entry; the other sheets are still
/// read.
pub fn xlsx_meaningful(path: &Path) -> HashMap<String, SheetColour> {
    try_xlsx_meaningful(path).unwrap_or_default()
}

fn try_xlsx_meaningful(path: &Path) -> Result<HashMap<String, SheetColour>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?)?;
    let styles = match zip_text(&mut zip, "xl/styles.xml")? {
        Some(xml) => self::styles(&xml).context("xl/styles.xml")?,
        None => Styles::default(),
    };
    let strings = match zip_text(&mut zip, "xl/sharedStrings.xml") {
        Ok(Some(xml)) => shared_runs(&xml).unwrap_or_default(),
        _ => Vec::new(),
    };
    let workbook = zip_text(&mut zip, "xl/workbook.xml")?.context("no xl/workbook.xml")?;
    let rels = zip_text(&mut zip, "xl/_rels/workbook.xml.rels")?
        .context("no xl/_rels/workbook.xml.rels")?;

    let mut targets: HashMap<String, String> = HashMap::new();
    let mut reader = Reader::from_str(&rels);
    loop {
        match reader.read_event()? {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == "Relationship" => {
                if let (Some(id), Some(target)) = (attr(&e, "Id"), attr(&e, "Target")) {
                    targets.insert(id, part_path(&target));
                }
            }
            _ => {}
        }
    }

    let mut sheets: Vec<(String, String)> = Vec::new();
    let mut reader = Reader::from_str(&workbook);
    loop {
        match reader.read_event()? {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == "sheet" => {
                if let (Some(name), Some(id)) = (attr(&e, "name"), attr_local(&e, "id")) {
                    sheets.push((name, id));
                }
            }
            _ => {}
        }
    }

    let mut out = HashMap::new();
    for (name, id) in sheets {
        let Some(part) = targets.get(&id) else {
            continue;
        };
        let Ok(Some(xml)) = zip_text(&mut zip, part) else {
            continue;
        };
        if let Ok(colour) = sheet_colour(&xml, &styles, &strings) {
            out.insert(name, colour);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn red() -> Colour {
        (Some("FFFF0000".to_string()), None)
    }

    fn none() -> Colour {
        (None, None)
    }

    fn grid(f: impl Fn(u32, u32) -> Colour) -> Vec<(u32, u32, Colour)> {
        let mut cells = Vec::new();
        for row in 1..=6 {
            for col in 0..=2 {
                cells.push((row, col, f(row, col)));
            }
        }
        cells
    }

    #[test]
    fn uniform_colour_is_decorative() {
        assert!(!varies(&grid(|_, _| red())));
    }

    #[test]
    fn column_colour_is_decorative() {
        let cells = grid(|_, col| if col == 1 { red() } else { none() });
        assert!(!varies(&cells));
    }

    #[test]
    fn row_bands_are_decorative() {
        let cells = grid(|row, _| if row % 2 == 0 { red() } else { none() });
        assert!(!varies(&cells));
    }

    /// A band covers the whole row. A status column can alternate by chance,
    /// in its fill or in its font, also beside a column with one colour.
    #[test]
    fn colour_that_alternates_in_some_columns_only_is_meaningful() {
        let font = (None, Some("FFFF0000".to_string()));
        for (columns, on, beside) in [
            (&[1][..], red(), none()),
            (&[0, 2], red(), none()),
            (&[1], font, none()),
            (&[1], none(), red()),
        ] {
            let cells = grid(|row, col| {
                if columns.contains(&col) && row % 2 == 0 {
                    on.clone()
                } else {
                    beside.clone()
                }
            });
            assert!(varies(&cells), "{columns:?} {on:?} {beside:?}");
        }
    }

    /// The limit of the rule: every column alternates here.
    #[test]
    fn a_status_column_in_a_table_with_row_bands_is_not_seen() {
        let green = (Some("FF00FF00".to_string()), None);
        let cells = grid(|row, col| match (row % 2, col) {
            (0, _) => red(),
            (_, 1) => green.clone(),
            _ => none(),
        });
        assert!(!varies(&cells));
    }

    #[test]
    fn bands_plus_column_colour_is_decorative() {
        let cells = grid(|row, col| {
            let fill = (row % 2 == 0).then(|| "FFEEEEEE".to_string());
            let font = (col == 2).then(|| "FF0000FF".to_string());
            (fill, font)
        });
        assert!(!varies(&cells));
    }

    #[test]
    fn one_red_cell_is_meaningful() {
        let cells = grid(|row, col| if (row, col) == (3, 1) { red() } else { none() });
        assert!(varies(&cells));
    }

    #[test]
    fn coloured_total_row_is_meaningful() {
        let cells = grid(|row, _| if row == 6 { red() } else { none() });
        assert!(varies(&cells));
    }

    #[test]
    fn one_data_row_with_one_red_cell_is_meaningful() {
        let cells = vec![(1, 0, none()), (1, 1, red())];
        assert!(varies(&cells));
    }

    #[test]
    fn one_data_row_without_colour_is_not_meaningful() {
        let cells = vec![(1, 0, none()), (1, 1, none())];
        assert!(!varies(&cells));
    }

    #[test]
    fn two_data_rows_with_different_colours_in_a_column_are_meaningful() {
        let green = (Some("FF00FF00".to_string()), None);
        let cells = vec![(1, 0, green), (2, 0, red())];
        assert!(varies(&cells));
    }

    #[test]
    fn two_data_rows_with_one_column_colour_are_not_meaningful() {
        let cells = vec![(1, 0, red()), (2, 0, red()), (1, 1, none()), (2, 1, none())];
        assert!(!varies(&cells));
    }

    #[test]
    fn three_data_rows_green_red_green_are_meaningful() {
        let green = || (Some("FF00FF00".to_string()), None);
        let cells = vec![(1, 0, green()), (2, 0, red()), (3, 0, green())];
        assert!(varies(&cells));
    }

    #[test]
    fn four_data_rows_with_row_bands_are_decorative() {
        let cells: Vec<_> = (1..=4)
            .map(|row| (row, 0, if row % 2 == 0 { red() } else { none() }))
            .collect();
        assert!(!varies(&cells));
    }

    use std::io::Write as _;

    fn zip_xlsx(parts: &[(&str, &str)]) -> tempfile::NamedTempFile {
        let parts: Vec<(&str, &[u8])> = parts.iter().map(|(n, b)| (*n, b.as_bytes())).collect();
        zip_xlsx_bytes(&parts)
    }

    fn zip_xlsx_bytes(parts: &[(&str, &[u8])]) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut z = zip::ZipWriter::new(file.reopen().unwrap());
        for (name, body) in parts {
            z.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(body).unwrap();
        }
        z.finish().unwrap();
        file
    }

    const WORKBOOK: &str = r#"<workbook xmlns:r="r"><sheets>
        <sheet name="S" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
    const RELS: &str = r#"<Relationships>
        <Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>"#;

    /// Styles: 0 plain, 1 red fill, 2 red font, 3 fill with patternType none,
    /// 4 theme fill tint 0.4, 5 theme fill tint 0.6.
    const STYLES: &str = r#"<styleSheet>
      <fonts count="2">
        <font><sz val="11"/></font>
        <font><color rgb="FFFF0000"/></font>
      </fonts>
      <fills count="5">
        <fill><patternFill patternType="none"/></fill>
        <fill><patternFill patternType="solid"><fgColor rgb="FFFF0000"/></patternFill></fill>
        <fill><patternFill patternType="none"><fgColor rgb="FFFF0000"/></patternFill></fill>
        <fill><patternFill patternType="solid"><fgColor theme="4" tint="0.4"/></patternFill></fill>
        <fill><patternFill patternType="solid"><fgColor theme="4" tint="0.6"/></patternFill></fill>
      </fills>
      <cellXfs count="6">
        <xf fontId="0" fillId="0"/>
        <xf fontId="0" fillId="1"/>
        <xf fontId="1" fillId="0"/>
        <xf fontId="0" fillId="2"/>
        <xf fontId="0" fillId="3"/>
        <xf fontId="0" fillId="4"/>
      </cellXfs>
      <dxfs count="1"><dxf><fill><patternFill><bgColor rgb="FF00FF00"/></patternFill></fill></dxf></dxfs>
    </styleSheet>"#;

    fn sheet(body: &str) -> String {
        format!("<worksheet>{body}</worksheet>")
    }

    fn read(sheet_xml: &str) -> SheetColour {
        let f = zip_xlsx(&[
            ("xl/workbook.xml", WORKBOOK),
            ("xl/_rels/workbook.xml.rels", RELS),
            ("xl/styles.xml", STYLES),
            ("xl/worksheets/sheet1.xml", sheet_xml),
        ]);
        xlsx_meaningful(f.path()).remove("S").unwrap()
    }

    /// Header row 1, data rows 2..=5, columns A..=C (zero-based (0,0)-(4,2)).
    fn plain_rows(styled: &[(&str, u32)]) -> String {
        let mut out = String::from("<sheetData>");
        for r in 1..=5 {
            out.push_str(&format!("<row r=\"{r}\">"));
            for c in ["A", "B", "C"] {
                let s = styled
                    .iter()
                    .find(|(a, _)| *a == format!("{c}{r}"))
                    .map_or(0, |(_, s)| *s);
                out.push_str(&format!("<c r=\"{c}{r}\" s=\"{s}\"><v>1</v></c>"));
            }
            out.push_str("</row>");
        }
        out.push_str("</sheetData>");
        out
    }

    /// The styles of the data cells B2 to B5.
    fn column_b(styles: [u32; 4]) -> [(&'static str, u32); 4] {
        let [b2, b3, b4, b5] = styles;
        [("B2", b2), ("B3", b3), ("B4", b4), ("B5", b5)]
    }

    const START: (u32, u32) = (0, 0);
    const END: (u32, u32) = (4, 2);

    #[test]
    fn fill_on_one_data_cell_is_meaningful() {
        let sc = read(&sheet(&plain_rows(&[("B3", 1)])));
        assert!(sc.meaningful(START, END));
    }

    #[test]
    fn pattern_type_none_is_no_fill() {
        let sc = read(&sheet(&plain_rows(&[("B3", 3)])));
        assert!(!sc.meaningful(START, END));
    }

    #[test]
    fn font_colour_counts() {
        let sc = read(&sheet(&plain_rows(&[("C4", 2)])));
        assert!(sc.meaningful(START, END));
    }

    #[test]
    fn missing_s_uses_style_zero() {
        // A2 is present without `s` inside a filled row: it is style 0, not
        // the row style.
        let body = r#"<sheetData><row r="1"><c r="A1"/></row>
            <row r="2" s="1" customFormat="1"><c r="A2"><v>1</v></c></row>
            <row r="3"><c r="A3" s="0"><v>1</v></c></row>
            <row r="4"><c r="A4" s="0"><v>1</v></c></row></sheetData>"#;
        assert!(!read(&sheet(body)).meaningful((0, 0), (3, 0)));
    }

    #[test]
    fn header_colour_is_ignored() {
        let sc = read(&sheet(&plain_rows(&[("A1", 1), ("B1", 2)])));
        assert!(!sc.meaningful(START, END));
    }

    #[test]
    fn empty_cell_takes_row_then_column_style() {
        // Row 3 has a fill; A3 has no `s`, and B3 and C3 are absent. Rows 3
        // and 5 share a parity, so the fill is not a row band.
        let body = r#"<sheetData>
            <row r="1"><c r="A1"/></row>
            <row r="2"><c r="A2"/><c r="B2"/><c r="C2"/></row>
            <row r="3" s="1" customFormat="1"><c r="A3"/></row>
            <row r="4"><c r="A4"/><c r="B4"/><c r="C4"/></row>
            <row r="5"><c r="A5"/><c r="B5"/><c r="C5"/></row></sheetData>"#;
        // A3 has no `s`, so only B3 and C3 can carry the row style: confirm
        // by checking a range whose only coloured cells are absent ones.
        assert!(read(&sheet(body)).meaningful((0, 1), (4, 2)));

        // A column style covers every row of one column: decorative.
        let body = r#"<cols><col min="2" max="2" style="1"/></cols><sheetData>
            <row r="1"><c r="A1"/></row>
            <row r="2"><c r="A2"/></row>
            <row r="3"><c r="A3"/></row>
            <row r="4"><c r="A4"/></row></sheetData>"#;
        assert!(!read(&sheet(body)).meaningful((0, 0), (3, 2)));
    }

    #[test]
    fn cell_style_beats_column_style() {
        // Column B is red. B3 is present with s="0", so it is plain and the
        // column is not uniform: meaningful only if the cell style wins.
        let body = r#"<cols><col min="2" max="2" style="1"/></cols><sheetData>
            <row r="1"><c r="A1"/></row>
            <row r="2"><c r="A2"/></row>
            <row r="3"><c r="B3" s="0"/></row>
            <row r="4"><c r="A4"/></row>
            <row r="5"><c r="A5"/></row></sheetData>"#;
        assert!(read(&sheet(body)).meaningful((0, 1), (4, 1)));
    }

    #[test]
    fn row_style_beats_column_style() {
        // Column B is red; row 3 is plain (style 0, customFormat) and B3 is
        // absent. Row 3 has the same parity as row 5, whose B5 is absent and
        // takes the column style: meaningful only if the row style wins.
        let body = r#"<cols><col min="2" max="2" style="1"/></cols><sheetData>
            <row r="1"><c r="A1"/></row>
            <row r="2"><c r="A2"/></row>
            <row r="3" s="0" customFormat="1"><c r="A3"/></row>
            <row r="4"><c r="A4"/></row>
            <row r="5"><c r="A5"/></row></sheetData>"#;
        assert!(read(&sheet(body)).meaningful((0, 1), (4, 1)));
    }

    #[test]
    fn prefixed_spreadsheetml_is_read() {
        let workbook = r#"<x:workbook xmlns:x="m" xmlns:rel="r"><x:sheets>
            <x:sheet name="S" sheetId="1" rel:id="rId1"/></x:sheets></x:workbook>"#;
        let styles = r#"<x:styleSheet xmlns:x="m">
            <x:fonts count="1"><x:font><x:sz val="11"/></x:font></x:fonts>
            <x:fills count="2">
              <x:fill><x:patternFill patternType="none"/></x:fill>
              <x:fill><x:patternFill patternType="solid"><x:fgColor rgb="FFFF0000"/></x:patternFill></x:fill>
            </x:fills>
            <x:cellXfs count="2"><x:xf fontId="0" fillId="0"/><x:xf fontId="0" fillId="1"/></x:cellXfs>
            </x:styleSheet>"#;
        let sheet_xml = r#"<x:worksheet xmlns:x="m"><x:sheetData>
            <x:row r="1"><x:c r="A1"/></x:row>
            <x:row r="2"><x:c r="A2" s="1"/></x:row>
            <x:row r="3"><x:c r="A3" s="0"/></x:row>
            <x:row r="4"><x:c r="A4" s="0"/></x:row></x:sheetData></x:worksheet>"#;
        let rels = r#"<Relationships>
            <Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>"#;
        let f = zip_xlsx(&[
            ("xl/workbook.xml", workbook),
            ("xl/_rels/workbook.xml.rels", rels),
            ("xl/styles.xml", styles),
            ("xl/worksheets/sheet1.xml", sheet_xml),
        ]);
        let sc = xlsx_meaningful(f.path()).remove("S").unwrap();
        assert!(sc.meaningful((0, 0), (3, 0)));
    }

    #[test]
    fn tint_makes_a_different_colour() {
        let diff = read(&sheet(&plain_rows(&column_b([4, 4, 5, 4]))));
        assert!(diff.meaningful(START, END));
        let same = read(&sheet(&plain_rows(&column_b([4; 4]))));
        assert!(!same.meaningful(START, END));
    }

    #[test]
    fn conditional_format_on_data_is_meaningful() {
        let body = format!(
            "{}<conditionalFormatting sqref=\"A1:A1 B3\"><cfRule type=\"x\"/></conditionalFormatting>",
            plain_rows(&[])
        );
        assert!(read(&sheet(&body)).meaningful(START, END));
    }

    #[test]
    fn conditional_format_on_header_only_is_not() {
        let body = format!(
            "{}<conditionalFormatting sqref=\"A1:C1\"><cfRule type=\"x\"/></conditionalFormatting>",
            plain_rows(&[])
        );
        assert!(!read(&sheet(&body)).meaningful(START, END));
    }

    #[test]
    fn absolute_and_relative_targets_resolve() {
        let rels = r#"<Relationships>
            <Relationship Id="rId1" Target="/xl/worksheets/sheet1.xml"/></Relationships>"#;
        let f = zip_xlsx(&[
            ("xl/workbook.xml", WORKBOOK),
            ("xl/_rels/workbook.xml.rels", rels),
            ("xl/styles.xml", STYLES),
            (
                "xl/worksheets/sheet1.xml",
                &sheet(&plain_rows(&[("B3", 1)])),
            ),
        ]);
        let sc = xlsx_meaningful(f.path()).remove("S").unwrap();
        assert!(sc.meaningful(START, END));
        // The relative form is exercised by every other test.
    }

    #[test]
    fn missing_styles_part_means_no_colour() {
        let f = zip_xlsx(&[
            ("xl/workbook.xml", WORKBOOK),
            ("xl/_rels/workbook.xml.rels", RELS),
            (
                "xl/worksheets/sheet1.xml",
                &sheet(&plain_rows(&[("B3", 1)])),
            ),
        ]);
        let sc = xlsx_meaningful(f.path()).remove("S").unwrap();
        assert!(!sc.meaningful(START, END));
    }

    #[test]
    fn missing_sheet_part_is_skipped() {
        let f = zip_xlsx(&[
            ("xl/workbook.xml", WORKBOOK),
            ("xl/_rels/workbook.xml.rels", RELS),
            ("xl/styles.xml", STYLES),
        ]);
        assert!(xlsx_meaningful(f.path()).is_empty());
    }

    #[test]
    fn missing_workbook_part_gives_no_facts() {
        let f = zip_xlsx(&[
            ("xl/_rels/workbook.xml.rels", RELS),
            ("xl/styles.xml", STYLES),
            (
                "xl/worksheets/sheet1.xml",
                &sheet(&plain_rows(&[("B3", 1)])),
            ),
        ]);
        assert!(xlsx_meaningful(f.path()).is_empty());
    }

    #[test]
    fn malformed_workbook_or_styles_part_gives_no_facts() {
        let sheet_xml = sheet(&plain_rows(&[("B3", 1)]));
        let bad = "<a></b>";
        let f = zip_xlsx(&[
            ("xl/workbook.xml", bad),
            ("xl/_rels/workbook.xml.rels", RELS),
            ("xl/styles.xml", STYLES),
            ("xl/worksheets/sheet1.xml", &sheet_xml),
        ]);
        assert!(xlsx_meaningful(f.path()).is_empty());
        let f = zip_xlsx(&[
            ("xl/workbook.xml", WORKBOOK),
            ("xl/_rels/workbook.xml.rels", bad),
            ("xl/styles.xml", STYLES),
            ("xl/worksheets/sheet1.xml", &sheet_xml),
        ]);
        assert!(xlsx_meaningful(f.path()).is_empty());
        let f = zip_xlsx(&[
            ("xl/workbook.xml", WORKBOOK),
            ("xl/_rels/workbook.xml.rels", RELS),
            ("xl/styles.xml", bad),
            ("xl/worksheets/sheet1.xml", &sheet_xml),
        ]);
        assert!(xlsx_meaningful(f.path()).is_empty());
    }

    #[test]
    fn malformed_sheet_part_is_skipped_and_others_are_read() {
        // The bad sheet comes first in workbook order, so the valid sheet
        // after it is read only if the loop continues past the bad one.
        let workbook = r#"<workbook xmlns:r="r"><sheets>
            <sheet name="Bad" sheetId="2" r:id="rId2"/>
            <sheet name="S" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
        let rels = r#"<Relationships>
            <Relationship Id="rId1" Target="worksheets/sheet1.xml"/>
            <Relationship Id="rId2" Target="worksheets/sheet2.xml"/></Relationships>"#;
        let f = zip_xlsx(&[
            ("xl/workbook.xml", workbook),
            ("xl/_rels/workbook.xml.rels", rels),
            ("xl/styles.xml", STYLES),
            (
                "xl/worksheets/sheet1.xml",
                &sheet(&plain_rows(&[("B3", 1)])),
            ),
            ("xl/worksheets/sheet2.xml", "<worksheet><sheetData></row>"),
        ]);
        let mut facts = xlsx_meaningful(f.path());
        assert!(!facts.contains_key("Bad"));
        assert!(facts.remove("S").unwrap().meaningful(START, END));
    }

    #[test]
    fn sheet_part_that_is_not_text_is_skipped_and_others_are_read() {
        // Bytes ff fe fd are not valid UTF-8, so the part cannot be read as
        // text. Only that sheet loses its colour result.
        let workbook = r#"<workbook xmlns:r="r"><sheets>
            <sheet name="Bad" sheetId="2" r:id="rId2"/>
            <sheet name="S" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
        let rels = r#"<Relationships>
            <Relationship Id="rId1" Target="worksheets/sheet1.xml"/>
            <Relationship Id="rId2" Target="worksheets/sheet2.xml"/></Relationships>"#;
        let good = sheet(&plain_rows(&[("B3", 1)]));
        let f = zip_xlsx_bytes(&[
            ("xl/workbook.xml", workbook.as_bytes()),
            ("xl/_rels/workbook.xml.rels", rels.as_bytes()),
            ("xl/styles.xml", STYLES.as_bytes()),
            ("xl/worksheets/sheet1.xml", good.as_bytes()),
            ("xl/worksheets/sheet2.xml", &[0xff, 0xfe, 0xfd]),
        ]);
        let mut facts = xlsx_meaningful(f.path());
        assert!(!facts.contains_key("Bad"));
        assert!(facts.remove("S").unwrap().meaningful(START, END));
    }

    /// Styles with one fill per entry of `fgs`, each a `fgColor` attribute
    /// list; style 0 is plain and style n uses fill n.
    fn read_fills(fgs: &[&str], sheet_xml: &str) -> SheetColour {
        let mut fills = String::from(r#"<fill><patternFill patternType="none"/></fill>"#);
        let mut xfs = String::from(r#"<xf fontId="0" fillId="0"/>"#);
        for (i, fg) in fgs.iter().enumerate() {
            fills.push_str(&format!(
                r#"<fill><patternFill patternType="solid"><fgColor {fg}/></patternFill></fill>"#
            ));
            xfs.push_str(&format!(r#"<xf fontId="0" fillId="{}"/>"#, i + 1));
        }
        let styles = format!(
            "<styleSheet><fonts><font><sz val=\"11\"/></font></fonts>\
             <fills>{fills}</fills><cellXfs>{xfs}</cellXfs></styleSheet>"
        );
        let f = zip_xlsx(&[
            ("xl/workbook.xml", WORKBOOK),
            ("xl/_rels/workbook.xml.rels", RELS),
            ("xl/styles.xml", &styles),
            ("xl/worksheets/sheet1.xml", sheet_xml),
        ]);
        xlsx_meaningful(f.path()).remove("S").unwrap()
    }

    /// Reads a sheet with the shared strings part `name`. Style 0 has the font
    /// colour `theme="1"`, and style 1 `theme="10"`.
    fn read_strings(name: &str, strings: &[u8], sheet_xml: &str) -> SheetColour {
        let styles = r#"<styleSheet><fonts><font><color theme="1"/></font>
            <font><color theme="10"/></font></fonts><fills><fill/></fills>
            <cellXfs><xf fontId="0" fillId="0"/><xf fontId="1" fillId="0"/></cellXfs></styleSheet>"#;
        let f = zip_xlsx_bytes(&[
            ("xl/workbook.xml", WORKBOOK.as_bytes()),
            ("xl/_rels/workbook.xml.rels", RELS.as_bytes()),
            ("xl/styles.xml", styles.as_bytes()),
            (name, strings),
            ("xl/worksheets/sheet1.xml", sheet_xml.as_bytes()),
        ]);
        xlsx_meaningful(f.path()).remove("S").unwrap()
    }

    fn read_with_strings(strings: &str, sheet_xml: &str) -> bool {
        read_strings("xl/sharedStrings.xml", strings.as_bytes(), sheet_xml).meaningful(START, END)
    }

    /// Two runs: one without properties, one with `colour`.
    fn runs(colour: &str) -> String {
        format!("<r><t>a</t></r><r><rPr><b/>{colour}</rPr><t>b</t></r>")
    }

    #[test]
    fn a_run_with_its_own_colour_is_meaningful() {
        for (colour, style, meaningful) in [
            (r#"<color rgb="FFFF0000"/>"#, 0, true),
            (r#"<color rgb="FFFF0000"/>"#, 1, true),
            // The colour of the default font, no colour, and automatic.
            (r#"<color theme="1"/>"#, 0, false),
            (r#"<color theme="1"/>"#, 1, false),
            ("", 0, false),
            (r#"<color auto="1"/>"#, 0, false),
            (r#"<color auto="true"/>"#, 0, false),
            // The default colour with a tint.
            (r#"<color theme="1" tint="0.5"/>"#, 0, true),
            // The colour of the cell's own font.
            (r#"<color theme="10"/>"#, 1, false),
            (r#"<color theme="10"/>"#, 0, true),
        ] {
            // Column B has one style, so only the run can be meaningful.
            let cells = |b3: &str| {
                let row = |r: u32, b: &str| format!(r#"<row r="{r}">{b}</row>"#);
                let plain = |r: u32| row(r, &format!(r#"<c r="B{r}" s="{style}"><v>1</v></c>"#));
                sheet(&format!(
                    "<sheetData>{}{}{}{}</sheetData>",
                    plain(2),
                    row(3, b3),
                    plain(4),
                    plain(5)
                ))
            };
            let runs = runs(colour);
            let strings = format!("<sst><si><t>x</t></si><si/><si>{runs}</si></sst>");
            let shared = cells(&format!(r#"<c r="B3" s="{style}" t="s"><v>2</v></c>"#));
            let inline = cells(&format!(
                r#"<c r="B3" s="{style}" t="inlineStr"><is>{runs}</is></c>"#
            ));
            // The number 2 is not a reference to string 2, and string 0 has no runs.
            let number = cells(&format!(r#"<c r="B3" s="{style}"><v>2</v></c>"#));
            let other = cells(&format!(r#"<c r="B3" s="{style}" t="s"><v>0</v></c>"#));
            assert_eq!(
                read_with_strings(&strings, &shared),
                meaningful,
                "{colour} {style}"
            );
            assert_eq!(
                read_with_strings("<sst/>", &inline),
                meaningful,
                "{colour} {style}"
            );
            assert!(!read_with_strings(&strings, &number));
            assert!(!read_with_strings(&strings, &other));
        }
    }

    /// Data rows are 2 to 5 and columns are A to C.
    #[test]
    fn a_coloured_run_outside_the_data_cells_is_not_meaningful() {
        let is = format!("<is>{}</is>", runs(r#"<color rgb="FFFF0000"/>"#));
        for (cell, meaningful) in [("A1", false), ("D3", false), ("A6", false), ("C5", true)] {
            let row = &cell[1..];
            let xml = sheet(&format!(
                r#"<sheetData><row r="{row}"><c r="{cell}" t="inlineStr">{is}</c></row></sheetData>"#
            ));
            assert_eq!(read_with_strings("<sst/>", &xml), meaningful, "{cell}");
        }
    }

    /// The colours of a tab or of a sparkline are not in a text.
    #[test]
    fn a_colour_element_outside_a_text_is_ignored() {
        let xml = sheet(
            r#"<sheetData><row r="2"><c r="A2" t="inlineStr"><is><t>a</t></is></c>
            <c r="B2"><v>1</v></c></row></sheetData><x><color rgb="FFFF0000"/></x>"#,
        );
        assert!(!read_with_strings("<sst/>", &xml));
    }

    /// An empty `<is/>` holds no text.
    #[test]
    fn a_colour_element_after_an_empty_text_is_ignored() {
        let xml = sheet(
            r#"<sheetData><row r="2"><c r="A2" t="inlineStr"><is/></c></row></sheetData>
            <x><color rgb="FFFF0000"/></x>"#,
        );
        assert!(!read_with_strings("<sst/>", &xml));
    }

    #[test]
    fn every_run_of_a_text_counts() {
        let run = |colour: &str| format!("<r><rPr><color {colour}/></rPr><t>a</t></r>");
        let (plain, red) = (run(r#"theme="1""#), run(r#"rgb="FFFF0000""#));
        for text in [format!("{plain}{red}"), format!("{red}{plain}")] {
            let cell = |attrs: &str, body: &str| {
                sheet(&format!(
                    r#"<sheetData><row r="2"><c r="A2" {attrs}>{body}</c></row></sheetData>"#
                ))
            };
            let shared = cell(r#"t="s""#, "<v>0</v>");
            assert!(read_with_strings(
                &format!("<sst><si>{text}</si></sst>"),
                &shared
            ));
            let inline = cell(r#"t="inlineStr""#, &format!("<is>{text}</is>"));
            assert!(read_with_strings("<sst/>", &inline));
        }
    }

    /// One string with a red run, used by cell B3.
    fn red_b3() -> (String, String) {
        let red = runs(r#"<color rgb="FFFF0000"/>"#);
        let b3 = r#"<sheetData><row r="3"><c r="B3" t="s"><v>0</v></c></row></sheetData>"#;
        (format!("<sst><si>{red}</si></sst>"), sheet(b3))
    }

    #[test]
    fn a_run_is_compared_with_the_bounds_of_the_used_range() {
        let (strings, xml) = red_b3();
        let facts = read_strings("xl/sharedStrings.xml", strings.as_bytes(), &xml);
        // B3 is a data cell, the header, and left of the used range.
        assert!(facts.meaningful((1, 1), (4, 2)));
        assert!(!facts.meaningful((2, 1), (4, 2)));
        assert!(!facts.meaningful((1, 2), (4, 3)));
    }

    /// A partly bold link repeats the link colour of its cell in each run.
    #[test]
    fn a_run_in_the_colour_of_its_link_cell_is_not_meaningful() {
        let is = runs(r#"<color theme="10"/>"#);
        let xml = sheet(&format!(
            r#"<sheetData><row r="3"><c r="B3" s="1" t="inlineStr"><is>{is}</is></c></row>
            </sheetData><hyperlinks><hyperlink ref="B3"/></hyperlinks>"#
        ));
        assert!(!read_with_strings("<sst/>", &xml));
    }

    /// The number 0 in B3 is not a reference to string 0.
    #[test]
    fn a_number_after_a_shared_string_is_not_a_reference() {
        let (strings, _) = red_b3();
        let xml = sheet(
            r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row>
            <row r="3"><c r="B3"><v>0</v></c></row></sheetData>"#,
        );
        assert!(!read_with_strings(&strings, &xml));
    }

    #[test]
    fn a_run_in_a_cell_without_a_reference_is_placed_by_position() {
        let (strings, _) = red_b3();
        let red = r#"<row><c t="s"><v>0</v></c></row>"#;
        let empty = "<row><c/></row>";
        let first = sheet(&format!("<sheetData>{red}{empty}</sheetData>"));
        let second = sheet(&format!("<sheetData>{empty}{red}</sheetData>"));
        assert!(!read_with_strings(&strings, &first));
        assert!(read_with_strings(&strings, &second));
        // The fourth cell of a row is right of the used range.
        let fourth = r#"<row/><row><c/><c/><c/><c t="s"><v>0</v></c></row>"#;
        let fourth = sheet(&format!("<sheetData>{fourth}</sheetData>"));
        assert!(!read_with_strings(&strings, &fourth));
    }

    #[test]
    fn shared_strings_can_have_a_namespace_prefix() {
        let (strings, xml) = red_b3();
        let prefixed = strings
            .replace("</", "</x:")
            .replace('<', "<x:")
            .replace("<x:/x:", "</x:");
        assert!(read_with_strings(&prefixed, &xml), "{prefixed}");
    }

    /// The rules are those of `calamine`, so that text and colour come from the
    /// same part.
    #[test]
    fn parts_are_found_as_calamine_finds_them() {
        let (strings, xml) = red_b3();
        let target = |t: &str| RELS.replace("worksheets/sheet1.xml", t);
        let meaningful = |rels: &str, change: fn(&str) -> String, sheet_name: &str| {
            let parts = [
                ("xl/workbook.xml", WORKBOOK),
                ("xl/_rels/workbook.xml.rels", rels),
                ("xl/styles.xml", STYLES),
                ("xl/sharedStrings.xml", &strings),
                (sheet_name, &xml),
            ]
            .map(|(name, body)| (change(name), body));
            let parts = parts.each_ref().map(|(n, b)| (n.as_str(), *b));
            let facts = xlsx_meaningful(zip_xlsx(&parts).path());
            facts.get("S").is_some_and(|f| f.meaningful(START, END))
        };
        let same = |n: &str| n.to_string();
        let part = "xl/worksheets/sheet1.xml";
        assert!(meaningful(RELS, same, part));
        assert!(meaningful(RELS, |n| n.to_uppercase(), part));
        assert!(meaningful(RELS, |n| n.replace('/', "\\"), part));
        // A target with a backslash names only the part with that exact name.
        let back = target(r"/xl\worksheets\sheet1.xml");
        assert!(meaningful(&back, same, r"xl\worksheets\sheet1.xml"));
        assert!(!meaningful(&back, same, part));
        // A part in another folder is not the part.
        assert!(!meaningful(RELS, same, "x/xl/worksheets/sheet1.xml"));
    }

    #[test]
    fn the_last_of_two_parts_with_the_same_name_counts() {
        let (red, xml) = red_b3();
        let plain = "<sst><si><t>a</t></si></sst>";
        let (lower, upper) = ("xl/sharedStrings.xml", "xl/SharedStrings.xml");
        for (first, second, meaningful) in [
            ((upper, plain), (lower, red.as_str()), true),
            ((lower, red.as_str()), (upper, plain), false),
        ] {
            let f = zip_xlsx(&[
                ("xl/workbook.xml", WORKBOOK),
                ("xl/_rels/workbook.xml.rels", RELS),
                first,
                second,
                ("xl/worksheets/sheet1.xml", &xml),
            ]);
            let facts = xlsx_meaningful(f.path()).remove("S").unwrap();
            assert_eq!(facts.meaningful(START, END), meaningful);
        }
    }

    /// The rules for columns and row bands are for the colour of whole cells.
    #[test]
    fn runs_in_every_row_or_in_every_other_row_are_meaningful() {
        let (strings, _) = red_b3();
        for step in [1, 2] {
            let rows: String = (2..=5)
                .step_by(step)
                .map(|r| {
                    let cells = ["A", "B", "C"]
                        .map(|c| format!(r#"<c r="{c}{r}" t="s"><v>0</v></c>"#))
                        .concat();
                    format!(r#"<row r="{r}">{cells}</row>"#)
                })
                .collect();
            let xml = sheet(&format!("<sheetData>{rows}</sheetData>"));
            assert!(read_with_strings(&strings, &xml), "step {step}");
        }
    }

    /// The first part cannot be parsed, the second is not text.
    #[test]
    fn unreadable_shared_strings_keep_the_other_colours() {
        let xml = sheet(&plain_rows(&[("B3", 1)]));
        for strings in [&b"<sst><si><rPr></sst>"[..], &[0xff, 0xfe, 0xfd]] {
            assert!(read_strings("xl/sharedStrings.xml", strings, &xml).meaningful(START, END));
        }
    }

    /// A text can repeat a colour many times, and many cells can use the text.
    #[test]
    fn a_repeated_colour_is_kept_once() {
        let run = |c: &str| format!("<r><rPr><color {c}/></rPr><t>a</t></r>");
        let (a, b) = (run(r#"theme="1""#), run(r#"theme="1" tint="0.5""#));
        let found = shared_runs(&format!("<sst><si>{a}{b}{a}{b}</si></sst>")).unwrap();
        assert_eq!(found, [["theme=1", "theme=1 tint=0.5"]]);
    }

    #[test]
    fn different_theme_colours_without_tint_differ() {
        let fgs = [r#"theme="4""#, r#"theme="5""#];
        let diff = read_fills(&fgs, &sheet(&plain_rows(&column_b([1, 1, 2, 1]))));
        assert!(diff.meaningful(START, END));
        let same = read_fills(&fgs, &sheet(&plain_rows(&column_b([1; 4]))));
        assert!(!same.meaningful(START, END));
    }

    /// Each gradient is compared with the first one. The colours after the
    /// fills belong to a border and to a conditional format.
    #[test]
    fn a_gradient_fill_is_known_by_the_colours_of_its_stops() {
        let gradient = |degree: u32, first: &str, middle: &str, last: &str| {
            format!(
                r#"<fill><gradientFill degree="{degree}"><stop position="0"><color {first}/></stop>
                <stop position="{middle}"><color {last}/></stop></gradientFill></fill>"#
            )
        };
        let (white, black) = (r#"rgb="FFFFFFFF""#, r#"rgb="FF000000""#);
        let theme = r#"theme="4" tint="0.4""#;
        let cases = [
            (gradient(90, white, "1", theme), false),
            (gradient(90, black, "1", theme), true),
            (gradient(90, white, "1", black), true),
            (gradient(90, white, "1", r#"theme="5" tint="0.4""#), true),
            (gradient(90, white, "1", r#"theme="4" tint="0.6""#), true),
            (gradient(45, white, "1", theme), false),
            (gradient(90, white, "0.5", theme), false),
        ];
        let fills: String = cases.iter().map(|(fill, _)| fill.as_str()).collect();
        let xfs: String = (0..=cases.len())
            .map(|i| format!(r#"<xf fontId="0" fillId="{i}"/>"#))
            .collect();
        let styles = format!(
            r#"<styleSheet><fonts><font/></fonts><fills><fill/>{fills}</fills>
            <borders><border><left><color rgb="FF123456"/></left></border></borders>
            <cellXfs>{xfs}</cellXfs><dxfs><dxf>{}</dxf></dxfs></styleSheet>"#,
            cases[1].0,
        );
        let meaningful =
            |b| read_with_styles(&styles, &sheet(&plain_rows(&column_b(b)))).meaningful(START, END);
        assert!(meaningful([0, 0, 1, 0]));
        for (i, (fill, differs)) in cases.iter().enumerate() {
            assert_eq!(meaningful([1, 1, i as u32 + 1, 1]), *differs, "{fill}");
        }
    }

    #[test]
    fn different_indexed_colours_differ() {
        let fgs = [r#"indexed="10""#, r#"indexed="11""#];
        let diff = read_fills(&fgs, &sheet(&plain_rows(&column_b([1, 1, 2, 1]))));
        assert!(diff.meaningful(START, END));
        let same = read_fills(&fgs, &sheet(&plain_rows(&column_b([1; 4]))));
        assert!(!same.meaningful(START, END));
    }

    fn with_cf(sqref: &str) -> SheetColour {
        read(&sheet(&format!(
            "{}<conditionalFormatting sqref=\"{sqref}\"><cfRule type=\"x\"/></conditionalFormatting>",
            plain_rows(&[])
        )))
    }

    #[test]
    fn conditional_format_outside_the_table_is_not_meaningful() {
        // Table C2:E6 is zero-based (1,2)-(5,4) with header row 2.
        let (start, end) = ((1, 2), (5, 4));
        // Left of the table.
        assert!(!with_cf("A3:B6").meaningful(start, end));
        // Right of the table.
        assert!(!with_cf("F3:G6").meaningful(start, end));
        // Below the table.
        assert!(!with_cf("C7:E9").meaningful(start, end));
        // Above the table (header row and rows before it).
        assert!(!with_cf("C1:E2").meaningful(start, end));
        // Control: inside the data area.
        assert!(with_cf("D4").meaningful(start, end));
    }

    #[test]
    fn conditional_format_on_an_edge_data_cell_is_meaningful() {
        // Table C2:E6 is zero-based (1,2)-(5,4), header row 2, data rows 3-6.
        let (start, end) = ((1, 2), (5, 4));
        // Last data row only.
        assert!(with_cf("C6").meaningful(start, end));
        // First data row only.
        assert!(with_cf("C3").meaningful(start, end));
        // Last column only.
        assert!(with_cf("E4").meaningful(start, end));
        // First column only.
        assert!(with_cf("C4").meaningful(start, end));
    }

    #[test]
    fn column_only_sqref_covers_every_row() {
        // Table A1:C6.
        assert!(with_cf("B:B").meaningful((0, 0), (5, 2)));
        // Column E is outside table A1:C6.
        assert!(!with_cf("E:E").meaningful((0, 0), (5, 2)));
    }

    #[test]
    fn row_only_sqref_covers_every_column() {
        // Table B1:D6 is (0,1)-(5,3); row 3 is a data row, row 1 the header.
        assert!(with_cf("3:3").meaningful((0, 1), (5, 3)));
        assert!(!with_cf("1:1").meaningful((0, 1), (5, 3)));
    }

    /// Header row and 4 data rows, columns A and B, no `r` on any `<c>`.
    /// Only the third row's second cell is red.
    fn rows_without_cell_refs(row_attr: impl Fn(u32) -> String) -> String {
        let mut out = String::from("<sheetData>");
        for r in 1..=5 {
            let s = u32::from(r == 3);
            out.push_str(&format!("<row{}><c/><c s=\"{s}\"/></row>", row_attr(r)));
        }
        out + "</sheetData>"
    }

    #[test]
    fn cells_without_a_reference_are_numbered_by_position() {
        let body = rows_without_cell_refs(|r| format!(" r=\"{r}\""));
        let sc = read(&sheet(&body));
        assert!(sc.meaningful((0, 0), (4, 1)));
        assert_eq!(sc.cell_colour(2, 1), sc.colour_of(1));
        assert_eq!(sc.cell_colour(2, 0), sc.colour_of(0));
    }

    #[test]
    fn rows_without_a_reference_are_numbered_from_the_first() {
        let sc = read(&sheet(&rows_without_cell_refs(|_| String::new())));
        assert_eq!(sc.cell_colour(2, 1), sc.colour_of(1));
        assert_eq!(sc.cell_colour(3, 1), sc.colour_of(0));
    }

    #[test]
    fn numbering_continues_after_empty_rows_and_referenced_cells() {
        // An empty `<row/>` takes one row number. A cell with `r` sets the
        // column of the cells after it.
        let body = r#"<sheetData><row/><row/>
            <row><c r="C3"/><c s="1"/></row>
            <row r="7"><c s="1"/></row><row><c s="1"/></row></sheetData>"#;
        let sc = read(&sheet(body));
        let red = sc.colour_of(1);
        assert_eq!(sc.cell_colour(2, 3), red);
        assert_eq!(sc.cell_colour(6, 0), red);
        assert_eq!(sc.cell_colour(7, 0), red);
        assert_eq!(sc.cells.len(), 4);
    }

    /// An Excel 2010 extension block holding one rule on `sqref`.
    fn x14(wrapper: &str, sqref: &str) -> String {
        format!(
            r#"<extLst><ext xmlns:x14="x14"><x14:{wrapper}s><x14:{wrapper} xmlns:xm="xm">
            <x14:cfRule type="iconSet"/><xm:sqref>{sqref}</xm:sqref>
            </x14:{wrapper}></x14:{wrapper}s></ext></extLst>"#
        )
    }

    fn with_x14(wrapper: &str, sqref: &str) -> SheetColour {
        read(&sheet(&(plain_rows(&[]) + &x14(wrapper, sqref))))
    }

    #[test]
    fn extension_conditional_format_on_data_is_meaningful() {
        let sc = with_x14("conditionalFormatting", "A1 B3:B4");
        assert!(sc.meaningful(START, END));
    }

    #[test]
    fn extension_conditional_format_on_header_only_is_not() {
        let sc = with_x14("conditionalFormatting", "A1:C1");
        assert!(!sc.meaningful(START, END));
    }

    #[test]
    fn sqref_outside_conditional_formatting_is_ignored() {
        // Data validations and sparklines also use `<xm:sqref>`.
        let sc = with_x14("dataValidation", "B3");
        assert!(!sc.meaningful(START, END));
        // Also after a conditional-format block has closed.
        let body =
            plain_rows(&[]) + &x14("conditionalFormatting", "A1") + &x14("dataValidation", "B3");
        assert!(!read(&sheet(&body)).meaningful(START, END));
    }

    /// Reads a one-sheet workbook with its own styles part.
    fn read_with_styles(styles: &str, sheet_xml: &str) -> SheetColour {
        let f = zip_xlsx(&[
            ("xl/workbook.xml", WORKBOOK),
            ("xl/_rels/workbook.xml.rels", RELS),
            ("xl/styles.xml", styles),
            ("xl/worksheets/sheet1.xml", sheet_xml),
        ]);
        xlsx_meaningful(f.path()).remove("S").unwrap()
    }

    /// Styles: 0 plain (theme 1 font); 1 theme link font; 2 theme link font
    /// on a red fill; 3 red font; 4 based on the Hyperlink cell style, with
    /// its RGB font; 5 that RGB font without the Hyperlink cell style; 6 a red
    /// fill.
    const LINK_STYLES: &str = r#"<styleSheet>
      <fonts>
        <font><color theme="1"/></font>
        <font><u/><color theme="10"/></font>
        <font><color rgb="FFFF0000"/></font>
        <font><u/><color rgb="FF0563C1"/></font>
      </fonts>
      <fills><fill/><fill><patternFill patternType="solid"><fgColor rgb="FFFF0000"/></patternFill></fill></fills>
      <cellStyleXfs><xf fontId="0" fillId="0"/><xf fontId="3" fillId="0"/></cellStyleXfs>
      <cellXfs>
        <xf fontId="0" fillId="0" xfId="0"/>
        <xf fontId="1" fillId="0" xfId="0"/>
        <xf fontId="1" fillId="1" xfId="0"/>
        <xf fontId="2" fillId="0" xfId="0"/>
        <xf fontId="3" fillId="0" xfId="1"/>
        <xf fontId="3" fillId="0" xfId="0"/>
        <xf fontId="0" fillId="1" xfId="0"/>
      </cellXfs>
      <cellStyles><cellStyle name="Normal" xfId="0" builtinId="0"/>
        <cellStyle name="Hyperlink" xfId="1" builtinId="8"/></cellStyles>
    </styleSheet>"#;

    /// Whether the 5-row table is meaningful with `styled` cells and the
    /// given `<hyperlink>` refs.
    fn with_links(styled: &[(&str, u32)], refs: &[&str]) -> bool {
        let links: String = refs
            .iter()
            .map(|r| format!(r#"<hyperlink ref="{r}" r:id="rId1"/>"#))
            .collect();
        let body = plain_rows(styled) + &format!("<hyperlinks>{links}</hyperlinks>");
        read_with_styles(LINK_STYLES, &sheet(&body)).meaningful(START, END)
    }

    #[test]
    fn the_link_font_of_a_hyperlink_cell_is_uncoloured() {
        assert!(!with_links(&[("B3", 1)], &["B3"]));
        // A `ref` may be a range.
        assert!(!with_links(&[("B3", 1), ("C3", 1), ("B4", 1)], &["B3:C4"]));
        // A sheet may have several ranges.
        assert!(!with_links(&[("B3", 1), ("B4", 1)], &["B3", "B4"]));
        // The font of the Hyperlink cell style is a link font too.
        assert!(!with_links(&[("B3", 5)], &["B3"]));
    }

    #[test]
    fn the_link_font_outside_a_link_still_counts() {
        assert!(with_links(&[("B3", 1)], &[]));
        assert!(with_links(&[("B3", 1)], &["C3", "B4"]));
        assert!(with_links(&[("B3", 5)], &[]));
    }

    #[test]
    fn a_cell_based_on_the_hyperlink_style_is_a_link() {
        // A `HYPERLINK()` formula cell has no `<hyperlink>` element.
        assert!(!with_links(&[("B3", 4)], &[]));
    }

    #[test]
    fn a_link_cell_keeps_its_fill_and_any_other_font_colour() {
        assert!(with_links(&[("B3", 2)], &["B3"]));
        assert!(with_links(&[("B3", 3)], &["B3"]));
        // A filled link looks like a filled cell with the default font.
        assert!(!with_links(&column_b([6, 2, 6, 6]), &["B3"]));
    }

    #[test]
    fn only_the_exact_theme_link_colours_are_link_colours() {
        let with_font = |colour: &str| {
            let styles = LINK_STYLES.replace(r#"theme="10""#, colour);
            let body = plain_rows(&[("B3", 1)])
                + r#"<hyperlinks><hyperlink ref="B3" r:id="rId1"/></hyperlinks>"#;
            read_with_styles(&styles, &sheet(&body)).meaningful(START, END)
        };
        assert!(!with_font(r#"theme="11""#));
        assert!(with_font(r#"theme="10" tint="0.4""#));
    }

    #[test]
    fn a_followed_hyperlink_style_is_a_link_style() {
        let styles = LINK_STYLES.replace(r#"builtinId="8""#, r#"builtinId="9""#);
        let body = plain_rows(&[("B3", 4)]);
        assert!(!read_with_styles(&styles, &sheet(&body)).meaningful(START, END));
        // Any other built-in style is not.
        let styles = LINK_STYLES.replace(r#"builtinId="8""#, r#"builtinId="3""#);
        assert!(read_with_styles(&styles, &sheet(&body)).meaningful(START, END));
    }

    #[test]
    fn row_style_without_custom_format_is_ignored() {
        let body = r#"<sheetData><row r="3" s="1"/></sheetData>"#;
        let sc = read(&sheet(body));
        assert_eq!(sc.cell_colour(2, 0), sc.colour_of(0));
    }

    #[test]
    fn automatic_font_colour_is_no_colour() {
        let styles = r#"<styleSheet>
            <fonts><font/><font><color auto="1"/></font>
            <font><color auto="true"/></font></fonts><fills><fill/></fills>
            <cellXfs><xf fontId="0" fillId="0"/><xf fontId="1" fillId="0"/>
            <xf fontId="2" fillId="0"/></cellXfs></styleSheet>"#;
        let facts = read_with_styles(styles, &sheet(""));
        assert_eq!([facts.colour_of(1), facts.colour_of(2)], [(None, None); 2]);
    }

    #[test]
    fn a_pattern_without_a_colour_is_the_default_fill() {
        // A pattern with a type and no `fgColor` is a fill; one without
        // `patternType` is not.
        let styles = r#"<styleSheet><fonts><font/></fonts>
            <fills><fill/><fill><patternFill patternType="gray125"/></fill>
            <fill><patternFill/></fill></fills>
            <cellXfs><xf fontId="0" fillId="0"/><xf fontId="0" fillId="1"/>
            <xf fontId="0" fillId="2"/></cellXfs></styleSheet>"#;
        let sc = read_with_styles(styles, &sheet(""));
        assert_eq!(sc.colour_of(1), (Some("default"), None));
        assert_eq!(sc.colour_of(2), (None, None));
    }

    #[test]
    fn only_the_colour_of_style_zero_counts_as_uncoloured() {
        // Style 0 has a theme font colour. Style 1 repeats it; style 2 adds
        // a fill to it.
        let styles = r#"<styleSheet>
            <fonts><font><color theme="1"/></font></fonts>
            <fills><fill/><fill><patternFill patternType="solid"><fgColor rgb="FFFF0000"/></patternFill></fill></fills>
            <cellXfs><xf fontId="0" fillId="0"/><xf fontId="0" fillId="0"/>
            <xf fontId="0" fillId="1"/></cellXfs></styleSheet>"#;
        let one_row = |s: u32| {
            sheet(&format!(
                r#"<sheetData><row r="2"><c r="A2" s="{s}"/></row></sheetData>"#
            ))
        };
        let data = ((0, 0), (1, 0));
        assert!(!read_with_styles(styles, &one_row(1)).meaningful(data.0, data.1));
        assert!(read_with_styles(styles, &one_row(2)).meaningful(data.0, data.1));
    }

    #[test]
    fn font_colour_on_a_one_row_table_is_meaningful() {
        let body = r#"<sheetData><row r="2"><c r="A2" s="2"/></row></sheetData>"#;
        assert!(read(&sheet(body)).meaningful((0, 0), (1, 0)));
    }

    #[test]
    fn cells_left_of_an_offset_table_are_ignored() {
        // Table C1:E5. A3 is red and outside it.
        let body = r#"<sheetData><row r="3"><c r="A3" s="1"/></row></sheetData>"#;
        assert!(!read(&sheet(body)).meaningful((0, 2), (4, 4)));
    }

    #[test]
    fn a_column_style_covers_its_whole_range() {
        let sc = read(&sheet(r#"<cols><col min="1" max="3" style="1"/></cols>"#));
        let red = sc.colour_of(1);
        for col in 0..=2 {
            assert_eq!(sc.cell_colour(1, col), red, "column {col}");
        }
        assert_eq!(sc.cell_colour(1, 3), sc.colour_of(0));
    }

    #[test]
    fn each_sheet_keeps_its_own_colour_under_its_unescaped_name() {
        let workbook = r#"<workbook xmlns:r="r"><sheets>
            <sheet name="Plain" r:id="rId1"/>
            <sheet name="R&amp;D" r:id="rId2"/></sheets></workbook>"#;
        let rels = r#"<Relationships>
            <Relationship Id="rId1" Target="worksheets/sheet1.xml"/>
            <Relationship Id="rId2" Target="worksheets/sheet2.xml"/></Relationships>"#;
        let f = zip_xlsx(&[
            ("xl/workbook.xml", workbook),
            ("xl/_rels/workbook.xml.rels", rels),
            ("xl/styles.xml", STYLES),
            ("xl/worksheets/sheet1.xml", &sheet(&plain_rows(&[]))),
            (
                "xl/worksheets/sheet2.xml",
                &sheet(&plain_rows(&[("B3", 1)])),
            ),
        ]);
        let facts = xlsx_meaningful(f.path());
        assert!(!facts["Plain"].meaningful(START, END));
        assert!(facts["R&D"].meaningful(START, END));
    }

    #[test]
    fn a_part_that_breaks_after_a_listed_entry_gives_no_facts() {
        // The partial list read before the error must not be kept.
        let workbook = r#"<workbook xmlns:r="r"><sheets>
            <sheet name="S" r:id="rId1"/></workbook>"#;
        let rels = r#"<Relationships>
            <Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Other>"#;
        for (workbook, rels) in [(workbook, RELS), (WORKBOOK, rels)] {
            let f = zip_xlsx(&[
                ("xl/workbook.xml", workbook),
                ("xl/_rels/workbook.xml.rels", rels),
                ("xl/styles.xml", STYLES),
                (
                    "xl/worksheets/sheet1.xml",
                    &sheet(&plain_rows(&[("B3", 1)])),
                ),
            ]);
            assert!(xlsx_meaningful(f.path()).is_empty());
        }
    }

    #[test]
    fn missing_relationships_part_gives_no_facts() {
        let f = zip_xlsx(&[
            ("xl/workbook.xml", WORKBOOK),
            ("xl/styles.xml", STYLES),
            (
                "xl/worksheets/sheet1.xml",
                &sheet(&plain_rows(&[("B3", 1)])),
            ),
        ]);
        assert!(xlsx_meaningful(f.path()).is_empty());
    }

    #[test]
    fn a_sheet_without_a_relationship_does_not_stop_the_others() {
        let workbook = r#"<workbook xmlns:r="r"><sheets>
            <sheet name="Lost" r:id="rId9"/>
            <sheet name="S" r:id="rId1"/></sheets></workbook>"#;
        let f = zip_xlsx(&[
            ("xl/workbook.xml", workbook),
            ("xl/_rels/workbook.xml.rels", RELS),
            ("xl/styles.xml", STYLES),
            (
                "xl/worksheets/sheet1.xml",
                &sheet(&plain_rows(&[("B3", 1)])),
            ),
        ]);
        let mut facts = xlsx_meaningful(f.path());
        assert!(!facts.contains_key("Lost"));
        assert!(facts.remove("S").unwrap().meaningful(START, END));
    }

    #[test]
    fn parse_ref_reads_cells_columns_and_rows() {
        assert_eq!(parse_ref("A1"), Some((Some(0), Some(0))));
        assert_eq!(parse_ref("Z2"), Some((Some(1), Some(25))));
        assert_eq!(parse_ref("AA10"), Some((Some(9), Some(26))));
        assert_eq!(parse_ref("ba3"), Some((Some(2), Some(52))));
        assert_eq!(parse_ref("C"), Some((None, Some(2))));
        assert_eq!(parse_ref("7"), Some((Some(6), None)));
        for bad in ["", "A0", "1A", "A1B", "$A$1"] {
            assert_eq!(parse_ref(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn attr_local_matches_the_name_under_any_prefix() {
        for content in [r#"sheet xr:uid="x" other:id="rId7""#, r#"sheet id="rId7""#] {
            let sheet = BytesStart::from_content(content, 5);
            assert_eq!(attr_local(&sheet, "id").as_deref(), Some("rId7"));
        }
    }

    #[test]
    fn a_referenced_cell_does_not_move_the_row_counter() {
        // `calamine` takes only the column from the `r` of an earlier cell.
        let body = r#"<sheetData><row><c r="A5"/></row>
            <row><c s="1"/></row></sheetData>"#;
        let sc = read(&sheet(body));
        assert_eq!(sc.cell_colour(1, 0), sc.colour_of(1));
    }

    #[test]
    fn row_style_applies_to_self_closing_and_unreferenced_rows() {
        let body = r#"<sheetData><row r="3" s="1" customFormat="1"/>
            <row s="2" customFormat="1"/></sheetData>"#;
        let sc = read(&sheet(body));
        assert_eq!(sc.cell_colour(2, 0), sc.colour_of(1));
        assert_eq!(sc.cell_colour(3, 0), sc.colour_of(2));
    }

    #[test]
    fn a_self_closing_conditional_format_does_not_stay_open() {
        let body = plain_rows(&[])
            + r#"<conditionalFormatting sqref="A1"/>"#
            + &x14("dataValidation", "B3");
        assert!(!read(&sheet(&body)).meaningful(START, END));
    }

    #[test]
    fn a_self_closing_sqref_adds_no_range() {
        let body =
            plain_rows(&[("B3", 1)]) + "<conditionalFormatting><sqref/></conditionalFormatting>";
        let sc = read(&sheet(&body));
        assert!(sc.conditional.is_empty());
        assert!(sc.meaningful(START, END));
    }
}
