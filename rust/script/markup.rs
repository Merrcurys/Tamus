//! Indent block markup in JSSP source. The only replaceable ranges are
//! whitespace between recognized block boundaries. Never serialize a DOM
//! over a template or interpret a script while formatting it.
use super::{MAX_SOURCE, validate_template};
use anyhow::{Context, Result, bail, ensure};

fn block(name: &str) -> bool {
    matches!(
        name,
        "html"
            | "head"
            | "body"
            | "header"
            | "footer"
            | "main"
            | "div"
            | "p"
            | "nav"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ol"
            | "ul"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "blockquote"
            | "aside"
            | "address"
            | "figure"
            | "figcaption"
            | "hr"
            | "table"
            | "thead"
            | "tbody"
            | "tfoot"
            | "tr"
            | "th"
            | "td"
            | "caption"
            | "colgroup"
            | "col"
            | "book"
            | "article"
            | "section"
            | "chapter"
            | "title"
            | "para"
            | "itemizedlist"
            | "orderedlist"
            | "listitem"
            | "informaltable"
            | "tgroup"
            | "colspec"
            | "row"
            | "entry"
            | "preface"
            | "appendix"
            | "simpara"
            | "sect1"
            | "sect2"
            | "sect3"
            | "sect4"
            | "sect5"
            | "info"
            | "abstract"
            | "programlisting"
            | "screen"
            | "pre"
            | "style"
            | "script"
    )
}

fn tag_end(tail: &str) -> Result<usize> {
    let mut at = 1;
    let mut quote = None;
    let bytes = tail.as_bytes();
    while at < bytes.len() {
        let c = bytes[at];
        if c == b'<' && bytes.get(at + 1) == Some(&b'%') {
            at += tail[at + 2..]
                .find("%>")
                .context("Не закрыта вставка JSSP в атрибуте")?
                + 4;
            continue;
        }
        if quote == Some(c) {
            quote = None
        } else if quote.is_none() {
            match c {
                b'>' => return Ok(at + 1),
                b'\'' | b'"' => quote = Some(c),
                b'<' => bail!("В разметке встретился незакрытый тег"),
                _ => {}
            }
        }
        at += 1;
    }
    bail!("Проверьте конец тега и кавычки")
}

/// Keep inline markup, attribute expressions, preformatted regions and
/// dynamic output byte-for-byte. Refuse ambiguous optional closing tags
/// instead of guessing at the nesting level.
pub fn format_template(source: &str) -> Result<String> {
    ensure!(source.len() <= MAX_SOURCE, "Шаблон JSSP превышает 256 КиБ");
    let lower = source.to_ascii_lowercase();
    let mut stack = Vec::<(&str, bool)>::new();
    let mut out = String::with_capacity(source.len());
    let mut previous: Option<bool> = None;
    let mut offset = 0;
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    while let Some(n) = source[offset..].find('<') {
        let at = offset + n;
        let tail = &source[at..];
        let gap = &source[offset..at];
        let special = [
            ("<%", "%>"),
            ("<!--", "-->"),
            ("<![CDATA[", "]]>"),
            ("<?", "?>"),
        ]
        .into_iter()
        .find(|&(open, _)| tail.starts_with(open));
        if let Some((open, close)) = special {
            let end = at
                + open.len()
                + tail[open.len()..]
                    .find(close)
                    .with_context(|| format!("Нет закрывающей последовательности {close}"))?
                + close.len();
            out.push_str(&source[offset..end]);
            offset = end;
            previous = None;
            continue;
        }
        let end = at + tag_end(tail)?;
        let tag = &lower[at..end];
        let close = tag.starts_with("</");
        let body = tag[1 + usize::from(close)..tag.len() - 1].trim_end();
        let name = body
            .split([' ', '\n', '\r', '\t', '/'])
            .next()
            .unwrap_or_default();
        let single = body.ends_with('/')
            || name.starts_with('!')
            || matches!(
                name,
                "hr" | "meta"
                    | "link"
                    | "img"
                    | "br"
                    | "input"
                    | "col"
                    | "base"
                    | "source"
                    | "area"
                    | "wbr"
                    | "param"
                    | "embed"
                    | "track"
            );
        if close {
            ensure!(
                stack.pop().is_some_and(|(s, _)| s == name),
                "Проверьте пару тегов у </{name}>"
            );
        }
        let preserve = stack.last().is_some_and(|e| e.1);
        let boundary = block(name) && !preserve;
        if boundary
            && previous.is_some_and(|open| !close || !open)
            && gap.bytes().all(|c| c.is_ascii_whitespace())
        {
            out.push_str(newline);
            for _ in 0..stack.len() {
                out.push_str("  ");
            }
        } else {
            out.push_str(gap);
        }
        out.push_str(&source[at..end]);
        offset = end;
        ensure!(
            out.len() <= MAX_SOURCE,
            "После форматирования размер превышает 256 КиБ"
        );
        let open = !close && !single;
        previous = boundary.then_some(open);
        if open {
            ensure!(
                stack.len() < 128,
                "Слишком глубокая вложенность для форматирования"
            );
            let raw = matches!(name, "textarea" | "script" | "style" | "title");
            stack.push((
                name,
                preserve
                    || raw
                    || tag.contains("xml:space")
                    || matches!(
                        name,
                        "pre"
                            | "code"
                            | "programlisting"
                            | "screen"
                            | "literallayout"
                            | "literal"
                            | "synopsis"
                    ),
            ));
            if raw {
                let end = lower[offset..]
                    .find(&format!("</{name}"))
                    .with_context(|| format!("Нет закрывающего тега </{name}>"))?
                    + offset;
                out.push_str(&source[offset..end]);
                offset = end;
                previous = None;
            }
        }
    }
    if let Some((name, _)) = stack.last() {
        bail!("Нет закрывающего тега </{name}>")
    }
    out.push_str(&source[offset..]);
    ensure!(
        out.len() <= MAX_SOURCE,
        "После форматирования размер превышает 256 КиБ"
    );
    // Code supported before formatting must remain a valid Tamus template.
    if out != source && validate_template(source).is_ok() {
        validate_template(&out)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indenting_blocks_keeps_inline_text_code_attributes_and_literal_regions() {
        let source = r#"<article><title>Модель</title><section><para a="<%= 1 > 0 %>">До <b>один</b><i>два</i> после</para><para><%= 7 > 2 %></para><programlisting><p>X</p><p> Y </p></programlisting><para xml:space="preserve"><p>A</p><p>B</p></para></section></article>"#;
        let result = format_template(source).unwrap();
        assert!(result.starts_with("<article>\n  <title>Модель</title>\n  <section>\n    <para"));
        assert!(result.ends_with("</para>\n  </section>\n</article>"));
        assert!(result.contains(r#"<para a="<%= 1 > 0 %>">До <b>один</b><i>два</i> после</para>"#));
        assert!(result.contains("<para><%= 7 > 2 %></para>"));
        assert!(result.contains("<programlisting><p>X</p><p> Y </p></programlisting>"));
        assert!(result.contains("<p>A</p><p>B</p>"));
        assert_eq!(format_template(&result).unwrap(), result);
        let s = "<div><pre> a\r\n  b</pre><script>if(x<y){};</script><p>Т</p></div>";
        assert_eq!(
            format_template(s).unwrap(),
            "<div>\r\n  <pre> a\r\n  b</pre>\r\n  <script>if(x<y){};</script>\r\n  <p>Т</p>\r\n</div>"
        );
    }
    #[test]
    fn bad_or_oversized_markup_fails_before_returning_a_replacement() {
        for s in [
            "<div>",
            "<table></div>",
            "<p x=\"a>",
            "<% x",
            "<p a='<% x'>",
            "<!--x",
            "<a><p></a>",
        ] {
            assert!(format_template(s).is_err(), "{s}");
        }
        assert!(format_template(&"<div>".repeat(129)).is_err());
        assert!(format_template(&"<p></p>".repeat(MAX_SOURCE / 7)).is_err());
    }
}
