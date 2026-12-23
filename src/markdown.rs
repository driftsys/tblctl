//! Finds GitHub-flavoured Markdown pipe tables in a document.

/// A pipe table found in a Markdown document.
#[derive(Debug, PartialEq)]
pub struct Table {
    /// 1-based line number of the header row.
    pub line: usize,
    /// Header cells.
    pub header: Vec<String>,
    /// Data rows, without the header row and the delimiter row.
    pub rows: Vec<Vec<String>>,
}

/// Returns every pipe table in `text`, in document order. Tables inside
/// fenced or indented code blocks or HTML comments are skipped. Tables inside
/// block quotes are found; line numbers are those of the file.
///
/// As in GFM, the header and delimiter rows must have the same number of
/// cells, body rows are cut or padded to that number, and the table ends at
/// a blank line, at a change of block-quote depth or at the start of another
/// block.
pub fn tables(text: &str) -> Vec<Table> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<(usize, &str)> = text.lines().map(unquote).collect();
    let mut out = Vec::new();
    // Open fence: marker character and length.
    let mut fence: Option<(char, usize)> = None;
    let mut comment = false;
    let mut i = 0;
    while i < lines.len() {
        let (depth, line) = lines[i];
        if comment {
            comment = !line.contains("-->");
            i += 1;
            continue;
        }
        if let Some((ch, len)) = fence {
            if let Some((c, n, rest)) = fence_marker(line) {
                if c == ch && n >= len && rest.trim().is_empty() {
                    fence = None;
                }
            }
            i += 1;
            continue;
        }
        if let Some((c, n, _)) = fence_marker(line) {
            fence = Some((c, n));
            i += 1;
            continue;
        }
        if indent(line) < 4 {
            if let Some(rest) = line.trim_start().strip_prefix("<!--") {
                comment = !rest.contains("-->");
                i += 1;
                continue;
            }
        }
        if i + 1 < lines.len()
            && lines[i + 1].0 == depth
            && indent(line) < 4
            && line.contains('|')
            && is_delimiter(lines[i + 1].1)
            && cells(line).len() == cells(lines[i + 1].1).len()
        {
            let header = cells(line);
            let width = header.len();
            let mut rows = Vec::new();
            let mut j = i + 2;
            while j < lines.len() && lines[j].0 == depth && !ends_table(lines[j].1) {
                let mut row = cells(lines[j].1);
                row.resize(width, String::new());
                rows.push(row);
                j += 1;
            }
            out.push(Table {
                line: i + 1,
                header,
                rows,
            });
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

/// Returns the block-quote depth of `line` and the line without its `>`
/// markers.
fn unquote(line: &str) -> (usize, &str) {
    let mut depth = 0;
    let mut rest = line;
    while indent(rest) < 4 {
        match rest.trim_start().strip_prefix('>') {
            Some(after) => {
                depth += 1;
                rest = after.strip_prefix(' ').unwrap_or(after);
            }
            None => break,
        }
    }
    (depth, rest)
}

/// Number of characters in a cell as rendered, measured on the raw Markdown
/// source of the cell. A backslash before ASCII punctuation counts as 1
/// character, and the escaped character does not open a link. Each `<br>`,
/// `<br/>` or `<br />` (any case) counts as 1 character. A link or image
/// `[text](url)` counts as `text` only. Text inside a code span counts as
/// written, backslashes included.
pub fn visible_len(cell: &str) -> usize {
    let mut n = 0;
    let mut rest = cell;
    while let Some(c) = rest.chars().next() {
        if c == '\\' && rest[1..].starts_with(|x: char| x.is_ascii_punctuation()) {
            n += 1;
            rest = &rest[2..];
            continue;
        }
        if c == '<' {
            if let Some(end) = rest.find('>') {
                let tag = rest[..=end].to_ascii_lowercase().replace(' ', "");
                if tag == "<br>" || tag == "<br/>" {
                    n += 1;
                    rest = &rest[end + 1..];
                    continue;
                }
            }
        }
        if c == '`' {
            let run = rest.chars().take_while(|x| *x == '`').count();
            let len = code_span_end(rest, run).unwrap_or(run);
            n += rest[..len].chars().count();
            rest = &rest[len..];
            continue;
        }
        let bang = usize::from(c == '!' && rest[1..].starts_with('['));
        if c == '[' || bang == 1 {
            let after = &rest[bang + 1..];
            let link = after.find("](").and_then(|close| {
                url_end(&after[close + 2..]).map(|end| (close, bang + 1 + close + 2 + end + 1))
            });
            if let Some((close, skip)) = link {
                n += after[..close].chars().count();
                rest = &rest[skip..];
                continue;
            }
        }
        n += 1;
        rest = &rest[c.len_utf8()..];
    }
    n
}

/// Number of characters of the visible text of a cell: [`visible_len`]
/// without the inline markup that renders as no text. On top of what
/// `visible_len` drops, it drops:
///
/// - an inline HTML tag such as `<b>`, `</span>` or `<td colspan="2">`, and
///   an HTML comment; `<br>` still counts as 1 character;
/// - the backticks of a code span, and the one space that pads each side of
///   it when both sides have one;
/// - emphasis and strikethrough delimiters (`*`, `**`, `_`, `__`, `~`, `~~`
///   and runs of three `*` or `_`) when a closing run of the same character
///   and length matches an opening run, with simplified flanking rules: an
///   opening run is followed by a non-space, a closing run follows a
///   non-space, and `_` does not open or close inside a word;
///
/// and counts a numeric character reference or a common named entity
/// (`&amp;`, `&nbsp;`, `&mdash;`, …) as 1 character. Link text is measured the
/// same way. Anything it does not recognise as markup counts as text, so the
/// result is never more than `visible_len` and errs towards counting markup.
pub fn text_len(cell: &str) -> usize {
    enum Tok {
        Text(usize),
        Delim {
            ch: char,
            len: usize,
            open: bool,
            close: bool,
        },
    }
    let mut toks = Vec::new();
    let mut prev: Option<char> = None;
    let mut rest = cell;
    while let Some(c) = rest.chars().next() {
        if c == '\\' {
            if let Some(e) = rest[1..].chars().next().filter(char::is_ascii_punctuation) {
                toks.push(Tok::Text(1));
                prev = Some(e);
                rest = &rest[2..];
                continue;
            }
        }
        if c == '<' {
            if let Some((len, br)) = html_tag(rest) {
                if br {
                    toks.push(Tok::Text(1));
                }
                prev = Some('>');
                rest = &rest[len..];
                continue;
            }
        }
        if c == '&' {
            if let Some(len) = entity(rest) {
                toks.push(Tok::Text(1));
                prev = Some(';');
                rest = &rest[len..];
                continue;
            }
        }
        if c == '`' {
            let run = rest.chars().take_while(|x| *x == '`').count();
            match code_span_end(rest, run) {
                Some(end) => {
                    let inner = &rest[run..end - run];
                    let padded = inner.len() >= 2
                        && inner.starts_with(' ')
                        && inner.ends_with(' ')
                        && !inner.trim().is_empty();
                    let n = inner.chars().count();
                    toks.push(Tok::Text(if padded { n - 2 } else { n }));
                    rest = &rest[end..];
                }
                None => {
                    toks.push(Tok::Text(run));
                    rest = &rest[run..];
                }
            }
            prev = Some('`');
            continue;
        }
        let bang = usize::from(c == '!' && rest[1..].starts_with('['));
        if c == '[' || bang == 1 {
            let after = &rest[bang + 1..];
            let link = after.find("](").and_then(|close| {
                url_end(&after[close + 2..]).map(|end| (close, bang + 1 + close + 2 + end + 1))
            });
            if let Some((close, skip)) = link {
                toks.push(Tok::Text(text_len(&after[..close])));
                prev = Some(')');
                rest = &rest[skip..];
                continue;
            }
        }
        if matches!(c, '*' | '_' | '~') {
            let len = rest.chars().take_while(|x| *x == c).count();
            let next = rest[len..].chars().next();
            let space = |x: Option<char>| x.is_none_or(char::is_whitespace);
            let word = |x: Option<char>| x.is_some_and(char::is_alphanumeric);
            let mut open = !space(next);
            let mut close = !space(prev);
            if c == '_' {
                open &= !word(prev);
                close &= !word(next);
            }
            let max = if c == '~' { 2 } else { 3 };
            toks.push(if len <= max {
                Tok::Delim {
                    ch: c,
                    len,
                    open,
                    close,
                }
            } else {
                Tok::Text(len)
            });
            prev = Some(c);
            rest = &rest[len..];
            continue;
        }
        toks.push(Tok::Text(1));
        prev = Some(c);
        rest = &rest[c.len_utf8()..];
    }
    // Pair each closing run with the nearest earlier opening run of the same
    // character and length; openers between them stay unpaired.
    let mut paired = vec![false; toks.len()];
    let mut openers: Vec<usize> = Vec::new();
    for i in 0..toks.len() {
        let Tok::Delim {
            ch,
            len,
            open,
            close,
        } = toks[i]
        else {
            continue;
        };
        if close {
            let found = openers.iter().rposition(
                |&j| matches!(toks[j], Tok::Delim { ch: c, len: l, .. } if c == ch && l == len),
            );
            if let Some(k) = found {
                paired[openers[k]] = true;
                paired[i] = true;
                openers.truncate(k);
                continue;
            }
        }
        if open {
            openers.push(i);
        }
    }
    toks.iter()
        .zip(paired)
        .map(|(t, p)| match t {
            Tok::Text(n) => *n,
            Tok::Delim { .. } if p => 0,
            Tok::Delim { len, .. } => *len,
        })
        .sum()
}

/// If `s` opens with an inline HTML tag or an HTML comment, returns its byte
/// length and whether it is a `<br>` tag. A tag is `<`, an optional `/`, a
/// letter, letters, digits or `-`, then `>`, `/>` or a space and attributes up
/// to the next `>`, with no `<` or line break before it.
fn html_tag(s: &str) -> Option<(usize, bool)> {
    if let Some(body) = s.strip_prefix("<!--") {
        return body.find("-->").map(|e| (4 + e + 3, false));
    }
    let after = &s[1..];
    let closing = after.starts_with('/');
    let name_at = 1 + usize::from(closing);
    let name: String = s[name_at..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let tail = &s[name_at + name.len()..];
    if !tail.starts_with(['>', '/', ' ', '\t']) {
        return None;
    }
    let end = tail.find('>')?;
    if tail[..end].contains(['<', '\n']) {
        return None;
    }
    if tail.starts_with('/') && end != 1 {
        return None;
    }
    let br = !closing && name.eq_ignore_ascii_case("br");
    Some((name_at + name.len() + end + 1, br))
}

/// Named entities counted as one character by [`text_len`]. An unknown name
/// such as `&foo;` renders as written and counts as text.
const ENTITIES: &[&str] = &[
    "amp", "lt", "gt", "quot", "apos", "nbsp", "copy", "reg", "trade", "hellip", "mdash", "ndash",
    "laquo", "raquo", "lsquo", "rsquo", "ldquo", "rdquo", "times", "divide", "deg", "plusmn",
    "middot", "bull", "euro", "pound", "yen", "cent", "sect", "para", "micro", "larr", "rarr",
    "uarr", "darr", "harr", "le", "ge", "ne", "asymp", "infin", "check", "zwj", "zwnj", "shy",
];

/// If `s` opens with a numeric character reference or a named entity of
/// [`ENTITIES`], returns its byte length.
fn entity(s: &str) -> Option<usize> {
    let body = &s[1..];
    let end = body.find(';')?;
    let name = &body[..end];
    let ok = if let Some(hex) = name
        .strip_prefix(['#'])
        .and_then(|n| n.strip_prefix(['x', 'X']))
    {
        (1..=6).contains(&hex.len()) && hex.chars().all(|c| c.is_ascii_hexdigit())
    } else if let Some(dec) = name.strip_prefix('#') {
        (1..=7).contains(&dec.len()) && dec.chars().all(|c| c.is_ascii_digit())
    } else {
        ENTITIES.contains(&name)
    };
    ok.then_some(1 + end + 1)
}

/// Byte length of the code span that opens `s` with `run` backticks, if a
/// closing run of the same length follows.
fn code_span_end(s: &str, run: usize) -> Option<usize> {
    let mut i = run;
    while let Some(off) = s[i..].find('`') {
        let start = i + off;
        let len = s[start..].chars().take_while(|x| *x == '`').count();
        if len == run {
            return Some(start + len);
        }
        i = start + len;
    }
    None
}

/// Index of the `)` that closes a link destination, allowing balanced
/// parentheses inside the URL.
fn url_end(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(i),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// Indentation in columns; a tab advances to the next multiple of 4.
fn indent(line: &str) -> usize {
    let mut col = 0;
    for c in line.chars() {
        match c {
            ' ' => col += 1,
            '\t' => col += 4 - col % 4,
            _ => break,
        }
    }
    col
}

/// Whether `text` is only one table: it starts on line 1, each line starts with
/// a pipe, and no other table follows.
pub fn is_one_table(text: &str) -> bool {
    text.lines().all(|l| l.trim_start().starts_with('|'))
        && matches!(tables(text).as_slice(), [table] if table.line == 1)
}

/// Returns the fence character, the fence length and the text after the
/// fence, if `line` opens or closes a fenced code block.
fn fence_marker(line: &str) -> Option<(char, usize, &str)> {
    if indent(line) >= 4 {
        return None;
    }
    let t = line.trim_start();
    let c = t.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let n = t.chars().take_while(|x| *x == c).count();
    (n >= 3).then(|| (c, n, &t[n..]))
}

/// True if `line` ends a table body: a blank line or the start of another
/// block (heading, fence, HTML block, list item, thematic break).
fn ends_table(line: &str) -> bool {
    let t = line.trim_start();
    t.is_empty()
        || t.starts_with('#')
        || t.starts_with('<')
        || fence_marker(line).is_some()
        || is_list_item(t)
        || is_thematic_break(t)
}

fn is_list_item(t: &str) -> bool {
    let marker = if t.starts_with(['-', '*', '+']) {
        1
    } else {
        let digits = t.chars().take_while(char::is_ascii_digit).count();
        if !(1..=9).contains(&digits) || !t[digits..].starts_with(['.', ')']) {
            return false;
        }
        digits + 1
    };
    t[marker..].is_empty() || t[marker..].starts_with([' ', '\t'])
}

fn is_thematic_break(t: &str) -> bool {
    let marks: Vec<char> = t.chars().filter(|c| *c != ' ' && *c != '\t').collect();
    marks.len() >= 3 && ['*', '-', '_'].contains(&marks[0]) && marks.iter().all(|c| *c == marks[0])
}

fn is_delimiter(line: &str) -> bool {
    let line = line.trim();
    if !line.contains('-') {
        return false;
    }
    let inner = line.strip_prefix('|').unwrap_or(line);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner.split('|').all(|cell| {
        let cell = cell.trim();
        let cell = cell.strip_prefix(':').unwrap_or(cell);
        let cell = cell.strip_suffix(':').unwrap_or(cell);
        !cell.is_empty() && cell.chars().all(|c| c == '-')
    })
}

/// Splits a table row into trimmed cells. `\|` is an escaped pipe.
fn cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = match line.strip_suffix('|') {
        Some(rest) if !rest.ends_with('\\') => rest,
        _ => line,
    };
    let mut out = Vec::new();
    let mut cell = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                cell.push('|');
                chars.next();
            }
            '|' => out.push(std::mem::take(&mut cell).trim().to_string()),
            _ => cell.push(c),
        }
    }
    out.push(cell.trim().to_string());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_table_with_line_header_and_rows() {
        let t = tables("intro\n\n| a | b |\n|:--|--:|\n| 1 | 2 |\n\nafter | x\n");
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].line, 3);
        assert_eq!(t[0].header, ["a", "b"]);
        assert_eq!(t[0].rows, [["1", "2"]]);
    }

    #[test]
    fn accepts_tables_without_outer_pipes() {
        let t = tables("a | b\n--- | ---\n1 | 2\n");
        assert_eq!(t[0].header, ["a", "b"]);
        assert_eq!(t[0].rows, [["1", "2"]]);
    }

    #[test]
    fn escaped_pipe_stays_in_the_cell() {
        let t = tables("| a |\n|---|\n| x \\| y |\n");
        assert_eq!(t[0].rows, [["x | y"]]);
    }

    #[test]
    fn skips_fenced_code() {
        assert!(tables("~~~\n| a |\n|---|\n~~~\n").is_empty());
    }

    #[test]
    fn header_and_delimiter_cell_counts_must_match() {
        assert!(tables("---\ntitle: a | b\n---\n").is_empty());
        assert!(tables("Use x | y\n---\n").is_empty());
    }

    #[test]
    fn shorter_inner_fence_does_not_close_outer_fence() {
        assert!(tables("````md\n```\n| a |\n|---|\n```\n````\n").is_empty());
    }

    #[test]
    fn skips_indented_code() {
        assert!(tables("    | a |\n    |---|\n    | 1 |\n").is_empty());
    }

    #[test]
    fn body_rows_take_the_header_width() {
        let t = tables("| a | b |\n|---|---|\n| 1 | 2 | 3 | 4 |\n| 5 |\n");
        assert_eq!(t[0].rows, [["1", "2"], ["5", ""]]);
    }

    #[test]
    fn row_without_pipe_continues_the_table_until_another_block() {
        let t = tables("a | b\n--- | ---\nfoo\n> quote | x\n");
        assert_eq!(t[0].rows, [["foo", ""]]);
    }

    #[test]
    fn visible_len_drops_link_urls() {
        assert_eq!(visible_len("plain"), 5);
        assert_eq!(visible_len("[spec](https://example.com/a/b/c)"), 4);
        assert_eq!(visible_len("see ![logo](x.png) and [a](b)"), 14);
        assert_eq!(visible_len("[not a link"), 11);
        assert_eq!(visible_len("Done!! [x](y)"), 8);
        assert_eq!(visible_len("[w](https://e.org/A_(b))"), 1);
    }

    #[test]
    fn list_item_thematic_break_or_html_ends_the_table() {
        for next in [
            "- item", "* item", "+ item", "1. item", "2) item", "***", "---", "___", "<div>",
        ] {
            let t = tables(&format!("| a |\n|---|\n| 1 |\n{next}\n"));
            assert_eq!(t[0].rows, [["1"]], "{next}");
        }
    }

    #[test]
    fn leading_bom_is_ignored() {
        let t = tables("\u{feff}| a |\n|---|\n| 1 |\n");
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].header, ["a"]);
    }

    #[test]
    fn finds_tables_in_block_quotes() {
        let t = tables("text\n> | a | b |\n> |---|---|\n> | 1 | 2 |\n\n> > | c |\n> > |---|\n> > | 3 |\n> > x\n");
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].line, 2);
        assert_eq!(t[0].header, ["a", "b"]);
        assert_eq!(t[0].rows, [["1", "2"]]);
        assert_eq!(t[1].line, 6);
        assert_eq!(t[1].rows, [vec!["3"], vec!["x"]]);
    }

    #[test]
    fn tab_indented_table_is_code() {
        assert!(tables("\t| a |\n\t|---|\n\t| 1 |\n").is_empty());
        assert!(tables("  \t| a |\n  \t|---|\n").is_empty());
    }

    #[test]
    fn skips_html_comments() {
        assert!(tables("<!--\n| a |\n|---|\n| 1 |\n-->\n").is_empty());
        assert!(tables("<!-- | a | -->\n").is_empty());
        let t = tables("<!-- x -->\n| a |\n|---|\n");
        assert_eq!(t[0].line, 2);
    }

    #[test]
    fn visible_len_counts_code_spans_and_escaped_brackets_literally() {
        assert_eq!(visible_len("`[a](bcdef)`"), 12);
        assert_eq!(visible_len("``x`[a](b)``"), 12);
        assert_eq!(visible_len("\\[a](bcdef)"), 10);
        assert_eq!(visible_len("`open [a](b)"), 7);
    }

    #[test]
    fn visible_len_counts_a_backslash_escape_as_one_character() {
        assert_eq!(visible_len(&"\\*".repeat(120)), 120);
        assert_eq!(visible_len("`a\\*b`"), 6);
        assert_eq!(visible_len("\\é"), 2);
        assert_eq!(visible_len("a\\"), 2);
    }

    #[test]
    fn visible_len_counts_a_br_tag_as_one_character() {
        assert_eq!(visible_len("a<br>b<BR/>c<br />d"), 7);
        assert_eq!(visible_len("`<br>`"), 6);
        assert_eq!(visible_len("a<b>"), 4);
    }

    #[test]
    fn text_len_drops_emphasis_and_strikethrough_delimiters() {
        assert_eq!(text_len("**bold** and _em_"), 11);
        assert_eq!(text_len("***x*** __y__ ~~z~~ ~w~"), 7);
        assert_eq!(text_len("[**spec**](https://e.org)"), 4);
        assert_eq!(text_len("**a *b* c**"), 5);
    }

    #[test]
    fn text_len_keeps_delimiters_that_are_not_markup() {
        assert_eq!(text_len("2 * 3 * 4"), 9);
        assert_eq!(text_len("snake_case_name"), 15);
        assert_eq!(text_len("**unclosed"), 10);
        assert_eq!(text_len("**a*"), 4);
        assert_eq!(text_len(r"\*\*a\*\*"), 5);
        assert_eq!(text_len("~~~~x~~~~"), 9);
    }

    #[test]
    fn text_len_drops_html_tags_and_counts_entities_as_one() {
        assert_eq!(text_len("<b>x</b><br>y"), 3);
        assert_eq!(text_len(r#"<span class="k">key</span>"#), 3);
        assert_eq!(text_len("a<!-- note -->b"), 2);
        assert_eq!(text_len("a &amp; b &#8212; c &#x2014;"), 11);
        assert_eq!(text_len("&foo; a < b > c"), 15);
        assert_eq!(text_len("<https://e.org>"), 15);
    }

    #[test]
    fn text_len_drops_code_span_backticks_and_padding() {
        assert_eq!(text_len("`code`"), 4);
        assert_eq!(text_len("`` a`b ``"), 3);
        assert_eq!(text_len("` `"), 1);
        assert_eq!(text_len("`**x**`"), 5);
        assert_eq!(text_len("`open"), 5);
    }

    #[test]
    fn text_len_is_never_more_than_visible_len() {
        for cell in [
            "plain",
            "[spec](https://e.org) **b**",
            "a<br>b",
            "`[a](b)`",
            "\\[a](b)",
            "2 * 3",
        ] {
            assert!(text_len(cell) <= visible_len(cell), "{cell}");
        }
    }

    #[test]
    fn skips_multi_line_html_comments() {
        assert!(tables("<!--\nnote\n| a |\n|---|\n-->\n").is_empty());
    }

    #[test]
    fn line_without_delimiter_is_not_a_table() {
        assert!(tables("| a |\n| b |\n").is_empty());
    }
}
