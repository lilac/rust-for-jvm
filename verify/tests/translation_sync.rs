//! The English text is authoritative; the Chinese file is a translation.
//!
//! Prose cannot be compared mechanically, but everything around it can. These tests fail when
//! someone edits one version and forgets the other: section numbering, fenced code blocks
//! (comments ignored), table shapes, external links and `§` cross-references must all match.

use std::fs;
use std::path::Path;

const EN: &str = "tutorial.md";
const ZH: &str = "tutorial.zh-CN.md";

#[derive(Default)]
struct Doc {
    /// (heading level, numbering key such as "3.4" or "appendix-A"; empty if unnumbered)
    headings: Vec<(usize, String)>,
    /// (info string, body) of every fenced code block
    blocks: Vec<(String, String)>,
    /// (rows, columns) of every table
    tables: Vec<(usize, usize)>,
    /// `§` references, one sorted list per top-level section
    refs: Vec<Vec<String>>,
    /// every https:// link, sorted
    urls: Vec<String>,
}

fn load(name: &str) -> Doc {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(name);
    let src = fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    parse(&src)
}

fn parse(src: &str) -> Doc {
    let mut doc = Doc { refs: vec![vec![]], ..Doc::default() };
    let mut open: Option<(String, Vec<&str>)> = None;
    let mut table: Option<(usize, usize)> = None;

    for line in src.lines() {
        if let Some(info) = line.strip_prefix("```") {
            match open.take() {
                Some((info, body)) => doc.blocks.push((info, body.join("\n"))),
                None => open = Some((info.trim().to_string(), vec![])),
            }
            continue;
        }
        if let Some((_, body)) = open.as_mut() {
            body.push(line);
            continue;
        }

        if line.starts_with('|') {
            table = Some(table.map_or((1, columns(line)), |(rows, cols)| (rows + 1, cols)));
        } else if let Some(t) = table.take() {
            doc.tables.push(t);
        }

        if line.starts_with('#') {
            let level = line.chars().take_while(|c| *c == '#').count();
            doc.headings.push((level, numbering_key(line[level..].trim())));
            if level == 2 {
                doc.refs.push(vec![]);
            }
        }
        let section = doc.refs.last_mut().expect("refs starts non-empty");
        section.extend(section_refs(line));
        doc.urls.extend(urls(line));
    }
    doc.tables.extend(table);
    doc.refs.iter_mut().for_each(|r| r.sort());
    doc.urls.sort();
    doc
}

/// "3.4 Interior mutability" -> "3.4"; "Appendix A: ..." / "附录 A：..." -> "appendix-A"; otherwise "".
fn numbering_key(heading: &str) -> String {
    for prefix in ["Appendix ", "附录 "] {
        if let Some(rest) = heading.strip_prefix(prefix) {
            return format!("appendix-{}", rest.chars().next().unwrap_or('?'));
        }
    }
    let number: String = heading.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    number.trim_end_matches('.').to_string()
}

/// Number of cells in a table row: unescaped `|` separators minus the outer pair.
fn columns(row: &str) -> usize {
    let mut previous = ' ';
    let mut pipes = 0usize;
    for c in row.chars() {
        if c == '|' && previous != '\\' {
            pipes += 1;
        }
        previous = c;
    }
    pipes.saturating_sub(1)
}

fn section_refs(line: &str) -> Vec<String> {
    line.match_indices('§')
        .map(|(i, mark)| {
            let digits: String = line[i + mark.len()..]
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            digits.trim_end_matches('.').to_string()
        })
        .collect()
}

fn urls(line: &str) -> Vec<String> {
    line.match_indices("https://")
        .map(|(i, _)| {
            line[i..]
                .chars()
                .take_while(|c| !c.is_whitespace() && !matches!(c, ')' | '`' | '"' | '>'))
                .collect()
        })
        .collect()
}

/// Code is compared without comments (they are translated). ASCII diagrams (`text`) are compared
/// verbatim. Assumes no string literal in the tutorial's code contains `//`.
fn normalise(info: &str, body: &str) -> String {
    if info == "text" {
        return body.to_string();
    }
    let mut without_block_comments = String::new();
    let mut rest = body;
    while let Some(start) = rest.find("/*") {
        without_block_comments.push_str(&rest[..start]);
        rest = rest[start..].find("*/").map_or("", |end| &rest[start + end + 2..]);
    }
    without_block_comments.push_str(rest);

    without_block_comments
        .lines()
        .map(|l| l.split("//").next().unwrap_or("").trim_end())
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn section_numbering_matches() {
    assert_eq!(load(EN).headings, load(ZH).headings, "headings differ between the two versions");
}

#[test]
fn code_blocks_match() {
    let (en, zh) = (load(EN), load(ZH));
    assert_eq!(en.blocks.len(), zh.blocks.len(), "the versions have a different number of code blocks");
    for (i, ((en_info, en_body), (zh_info, zh_body))) in en.blocks.iter().zip(&zh.blocks).enumerate() {
        assert_eq!(en_info, zh_info, "code block #{i}: info strings differ");
        assert_eq!(
            normalise(en_info, en_body),
            normalise(zh_info, zh_body),
            "code block #{i} (```{en_info}) differs between the versions (comments are ignored)"
        );
    }
}

#[test]
fn table_shapes_match() {
    assert_eq!(load(EN).tables, load(ZH).tables, "table shapes (rows, columns) differ");
}

#[test]
fn external_links_match() {
    assert_eq!(load(EN).urls, load(ZH).urls, "external links differ");
}

#[test]
fn section_cross_references_match() {
    assert_eq!(load(EN).refs, load(ZH).refs, "§ cross-references differ (compared per top-level section)");
}
