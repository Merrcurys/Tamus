use super::*;
use html5gum::{Token, Tokenizer};

#[derive(Default)]
struct Parser {
    view: Description,
    style: u8,
    stack: Vec<(String, u8)>,
    skip: Option<(String, usize)>,
    exact: bool,
    pre: bool,
    paragraph: bool,
    space: Option<u8>,
    lists: Vec<Option<u32>>,
}

fn tag_style(name: &str) -> u8 {
    match name {
        "b" | "strong" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "th" => BOLD,
        "i" | "em" => ITALIC,
        "u" | "ins" => UNDERLINE,
        "s" | "del" | "strike" => STRIKE,
        _ => 0,
    }
}
fn css(text: &str) -> u8 {
    let mut bits = 0;
    for property in text.split(';') {
        let Some((key, value)) = property.split_once(':') else {
            continue;
        };
        let prop = key.trim().to_ascii_lowercase();
        for word in value.split_ascii_whitespace() {
            bits |= match (prop.as_str(), word.to_ascii_lowercase().as_str()) {
                ("font-weight", "bold" | "700" | "800" | "900") => BOLD,
                ("font-style", "italic" | "oblique") => ITALIC,
                ("text-decoration" | "text-decoration-line", "underline") => UNDERLINE,
                ("text-decoration" | "text-decoration-line", "line-through") => STRIKE,
                _ => 0,
            };
        }
    }
    bits
}

fn block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "li"
            | "pre"
            | "blockquote"
            | "tr"
            | "table"
            | "ol"
            | "ul"
            | "hr"
            | "section"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
    )
}
impl Parser {
    fn push(&mut self, c: char, style: u8) {
        self.view.text.push(c);
        self.view
            .marks
            .extend(std::iter::repeat_n(style, c.len_utf8()));
    }
    fn text(&mut self, s: &str) {
        for c in s.chars() {
            if !self.pre && !self.exact && c.is_ascii_whitespace() {
                self.space.get_or_insert(self.style);
                continue;
            }
            if self.paragraph && !self.view.text.is_empty() && !self.view.text.ends_with('\n') {
                self.push('\n', 0);
            } else if let Some(style) = self.space
                && !self.view.text.is_empty()
                && !self.view.text.ends_with([' ', '\n', '\t'])
            {
                self.push(' ', style);
            }
            self.paragraph = false;
            self.space = None;
            self.push(c, self.style);
        }
    }
    fn enter(&mut self, name: &str, flags: u8, start: Option<u32>) -> Result<()> {
        if block(name) {
            self.paragraph = true;
            self.space = None;
        }
        if !matches!(
            name,
            "html"
                | "body"
                | "p"
                | "div"
                | "b"
                | "strong"
                | "i"
                | "em"
                | "u"
                | "s"
                | "del"
                | "strike"
                | "br"
        ) {
            self.view.extra = true;
        }
        match name {
            "br" => {
                self.push('\n', self.style);
                self.paragraph = false;
                self.space = None;
            }
            "pre" => self.pre = true,
            "ol" | "ul" => {
                ensure!(self.lists.len() < 128, "Слишком глубокий список");
                self.lists
                    .push((name == "ol").then_some(start.unwrap_or(1)));
            }
            "li" => {
                if let Some(Some(n)) = self.lists.last_mut() {
                    let current = start.unwrap_or(*n);
                    *n = current.saturating_add(1);
                    self.text(&format!("{current}. "));
                } else {
                    self.text("• ");
                }
            }
            "td" | "th" if !self.paragraph && !self.view.text.is_empty() => {
                self.space = None;
                self.push('\t', 0);
            }
            _ => {}
        }
        let next = tag_style(name) | flags;
        if next != 0 {
            ensure!(
                self.stack.len() < 256,
                "Слишком большая глубина форматирования"
            );
            self.stack.push((name.to_owned(), self.style));
            self.style |= next;
        }
        Ok(())
    }
    fn end(&mut self, name: &str) {
        if let Some((tag, level)) = &mut self.skip {
            if tag == name {
                *level -= 1;
                if *level == 0 {
                    self.skip = None;
                }
            }
            return;
        }
        if block(name) {
            self.paragraph = true;
            self.space = None;
        }
        if name == "pre" {
            self.pre = false;
        }
        if matches!(name, "ol" | "ul") {
            self.lists.pop();
        }
        if let Some(i) = self.stack.iter().rposition(|(tag, _)| tag == name) {
            self.style = self.stack[i].1;
            self.stack.truncate(i);
        }
    }
}

pub(super) fn parse(source: &str) -> Result<Description> {
    ensure!(
        source.len() <= 8 * 1024 * 1024,
        "Для предпросмотра размер описания должен быть не больше 8 МиБ"
    );
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    if !source.contains(['<', '&']) {
        return Ok(Description::plain(source));
    }
    let inner = source.strip_prefix(START).and_then(|s| s.strip_suffix(END));
    let mut p = Parser {
        exact: inner.is_some(),
        ..Default::default()
    };
    for (i, t) in Tokenizer::new(inner.unwrap_or(source)).enumerate() {
        ensure!(
            i < 500_000 && p.view.text.len() <= 8 * 1024 * 1024,
            "Слишком сложное описание"
        );
        match t? {
            Token::StartTag(tag) => {
                let name = std::str::from_utf8(&tag.name)?;
                if let Some((tag_name, level)) = &mut p.skip {
                    if tag_name == name && !tag.self_closing {
                        *level += 1;
                    }
                    continue;
                }
                if matches!(
                    name,
                    "script"
                        | "style"
                        | "head"
                        | "iframe"
                        | "svg"
                        | "object"
                        | "template"
                        | "noscript"
                        | "canvas"
                        | "audio"
                        | "video"
                ) {
                    p.view.extra = true;
                    if !tag.self_closing {
                        p.skip = Some((name.into(), 1));
                    }
                    continue;
                }
                let mut flags = 0;
                let mut start = None;
                for (attr, value) in &tag.attributes {
                    p.view.extra = true;
                    let v = std::str::from_utf8(value)?;
                    match &attr[..] {
                        b"style" => flags = css(v),
                        b"start" | b"value" => start = v.trim().parse().ok(),
                        b"alt" if name == "img" => p.text(v),
                        _ => {}
                    }
                }
                p.enter(name, flags, start)?;
                if tag.self_closing
                    || matches!(name, "br" | "img" | "hr" | "input" | "meta" | "link")
                {
                    p.end(name);
                }
            }
            Token::EndTag(tag) => p.end(std::str::from_utf8(&tag.name)?),
            Token::String(text) if p.skip.is_none() => p.text(std::str::from_utf8(&text)?),
            _ => p.view.extra = true,
        }
    }
    Ok(p.view)
}
