//! Single-pass parser for inline-XBRL 10-K HTML.
//!
//! SEC filings carry no `<th>`, `<sup>` or `<thead>`: headers, units and footnote markers are only
//! visual styling. This parser rebuilds that structure and keeps the byte span of every element in one
//! flat text, so every chunker can be scored against the same ground truth.
use memchr::{memchr, memmem};
use rustc_hash::FxHashMap;

pub type Span = (usize, usize);
#[derive(Debug, Clone, Default)]
pub struct Context {
    pub start: Option<String>,
    pub end: String,
    pub dims: Vec<(String, String)>,
}
#[derive(Debug, Clone)]
pub struct Fact {
    pub name: String,
    pub ctx: String,
    pub unit: String,
    pub scale: i32,
    pub neg: bool,
    pub raw: String,
    pub span: Span,
    /// (block, row, first column, last column) when the fact sits in a table.
    pub cell: Option<(usize, usize, usize, usize)>,
    pub block: usize,
}
impl Fact {
    pub fn value(&self) -> Option<f64> {
        let v: f64 = self.raw.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse().ok()?;
        Some(v * 10f64.powi(self.scale) * if self.neg { -1.0 } else { 1.0 })
    }
}
#[derive(Debug, Clone)]
pub struct Cell {
    pub c0: usize,
    pub c1: usize,
    pub span: Span,
    pub marks: Vec<String>,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RowKind {
    Header,
    Section,
    Data,
}
#[derive(Debug, Clone)]
pub struct Row {
    pub kind: RowKind,
    pub span: Span,
    pub cells: Vec<Cell>,
}
#[derive(Debug, Clone, Default)]
pub struct Table {
    pub rows: Vec<Row>,
    /// Blocks just above the table that title or caption it.
    pub lead: Vec<usize>,
    /// Footnote blocks just below it, by marker.
    pub notes: Vec<(String, usize)>,
    /// Text that states the scale, such as "(in millions)".
    pub unit: Option<Span>,
}
#[derive(Debug, Clone)]
pub enum Kind {
    Heading(u8),
    Para,
    Note(String),
    Table(Table),
}
#[derive(Debug, Clone)]
pub struct Block {
    pub kind: Kind,
    pub span: Span,
}
#[derive(Debug, Default)]
pub struct Doc {
    pub text: String,
    pub blocks: Vec<Block>,
    pub facts: Vec<Fact>,
    pub ctx: FxHashMap<String, Context>,
}

#[derive(Default, Clone)]
struct Buf {
    s: String,
    facts: Vec<RawFact>,
    marks: Vec<String>,
    bold: usize,
    ital: usize,
    chars: usize,
}
#[derive(Clone)]
struct RawFact {
    name: String,
    ctx: String,
    unit: String,
    scale: i32,
    neg: bool,
    span: Span,
}
impl Buf {
    fn push(&mut self, t: &str, st: Style) {
        for ch in t.chars() {
            let ch = if ch.is_whitespace() || ch == '\u{a0}' || ch == '\u{200b}' { ' ' } else { ch };
            if ch == ' ' {
                if !self.s.is_empty() && !self.s.ends_with(' ') {
                    self.s.push(' ');
                }
                continue;
            }
            self.s.push(ch);
            self.chars += 1;
            self.bold += st.bold as usize;
            self.ital += st.ital as usize;
        }
    }
    fn trim(&mut self) {
        while self.s.ends_with(' ') {
            self.s.pop();
        }
        let n = self.s.len();
        for f in &mut self.facts {
            f.span.1 = f.span.1.min(n);
            f.span.0 = f.span.0.min(n);
        }
    }
}
#[derive(Clone, Copy, Default)]
struct Style {
    bold: bool,
    ital: bool,
    sup: bool,
    hide: bool,
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let b = tag.as_bytes();
    for i in memmem::find_iter(b, name.as_bytes()) {
        let e = i + name.len();
        if i > 0 && b[i - 1].is_ascii_whitespace() && b.get(e) == Some(&b'=') {
            let q = *b.get(e + 1)?;
            if q != b'"' && q != b'\'' {
                return None;
            }
            let s = e + 2;
            return Some(&tag[s..s + memchr(q, &b[s..])?]);
        }
    }
    None
}
fn style(tag: &str, base: Style) -> Style {
    let mut s = base;
    if let Some(a) = attr(tag, "style") {
        let a: String = a.chars().filter(|c| *c != ' ').collect::<String>().to_ascii_lowercase();
        if let Some(i) = a.find("font-weight:") {
            let v = &a[i + 12..];
            s.bold = v.starts_with("bold")
                || v.starts_with('6')
                || v.starts_with('7')
                || v.starts_with('8')
                || v.starts_with('9');
        }
        if let Some(i) = a.find("font-style:") {
            s.ital = a[i + 11..].starts_with("italic");
        }
        if a.contains("vertical-align:super") || (a.contains("position:relative") && a.contains("top:-")) {
            s.sup = true;
        }
        if a.contains("display:none") {
            s.hide = true;
        }
    }
    s
}
fn unescape(s: &str) -> std::borrow::Cow<'_, str> {
    if memchr(b'&', s.as_bytes()).is_none() {
        return s.into();
    }
    let mut o = String::with_capacity(s.len());
    let mut r = s;
    while let Some(i) = r.find('&') {
        o.push_str(&r[..i]);
        r = &r[i..];
        let Some(e) = r.bytes().take(12).position(|b| b == b';') else {
            o.push('&');
            r = &r[1..];
            continue;
        };
        let n = &r[1..e];
        let c = if let Some(h) = n.strip_prefix("#x").or(n.strip_prefix("#X")) {
            u32::from_str_radix(h, 16).ok().and_then(char::from_u32)
        } else if let Some(d) = n.strip_prefix('#') {
            d.parse().ok().and_then(char::from_u32)
        } else {
            match n {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                "rsquo" => Some('’'),
                "lsquo" => Some('‘'),
                "rdquo" => Some('”'),
                "ldquo" => Some('“'),
                "mdash" => Some('—'),
                "ndash" => Some('–'),
                "bull" => Some('•'),
                "reg" => Some('®'),
                _ => None,
            }
        };
        match c {
            Some(c) => {
                o.push(c);
                r = &r[e + 1..];
            }
            None => {
                o.push('&');
                r = &r[1..];
            }
        }
    }
    o.push_str(r);
    o.into()
}
/// Split "(1)(b)" or "1,2" into marker names. Empty when the text is not a footnote marker.
pub fn markers(t: &str) -> Vec<String> {
    let t = t.trim();
    if t.is_empty() || t.len() > 16 {
        return vec![];
    }
    let v: Vec<String> =
        t.split(['(', ')', ',', ' ', '[', ']']).filter(|x| !x.is_empty()).map(|x| x.to_lowercase()).collect();
    let ok = |x: &String| {
        x.chars().all(|c| "*†‡§#".contains(c))
            || (x.len() <= 2 && x.chars().all(|c| c.is_ascii_digit()))
            || (x.len() == 1 && x.chars().all(|c| c.is_ascii_lowercase()))
    };
    if v.iter().all(ok) {
        v
    } else {
        vec![]
    }
}
fn is_year(t: &str) -> bool {
    t.len() == 4 && (t.starts_with("19") || t.starts_with("20")) && t.bytes().all(|b| b.is_ascii_digit())
}
pub fn is_number(t: &str) -> bool {
    let x: String = t.chars().filter(|c| !"$(),%. -–—−€£¥".contains(*c)).collect();
    if x.is_empty() {
        return t.contains(['—', '–', '-']) && t.len() < 8;
    }
    x.bytes().all(|b| b.is_ascii_digit()) && !is_year(t.trim())
}
fn unit_phrase(t: &str) -> bool {
    let l = t.to_lowercase();
    (l.contains("million") || l.contains("thousand") || l.contains("billion"))
        && (l.contains("in million")
            || l.contains("in thousand")
            || l.contains("in billion")
            || l.contains("millions of")
            || l.contains("thousands of")
            || l.contains("billions of")
            || l.contains("(millions")
            || l.contains("(thousands")
            || l.contains("(billions")
            || l.trim() == "millions"
            || l.trim() == "thousands"
            || l.starts_with("millions"))
}
fn note_start(t: &str) -> Option<String> {
    let t = t.trim_start();
    if let Some(r) = t.strip_prefix('(') {
        let e = r.find(')')?;
        let m = markers(&r[..e]);
        return (e <= 2 && m.len() == 1 && r.len() > e + 6).then(|| m[0].clone());
    }
    let m: String = t.chars().take_while(|c| "*†‡§".contains(*c)).collect();
    (!m.is_empty() && t.len() > m.len() + 5).then_some(m)
}

enum Raw {
    Text(Buf, Option<String>),
    Table(Vec<Vec<(usize, usize, Buf)>>),
    Page,
}

pub fn parse(html: &str) -> Doc {
    let b = html.as_bytes();
    let mut pos = 0;
    let mut st: Vec<(Style, u64)> = Vec::with_capacity(64);
    let mut cur = Style::default();
    let mut raws: Vec<Raw> = vec![];
    let mut buf = Buf::default();
    let mut sup = String::new();
    let mut first_sup: Option<String> = None;
    let (mut depth, mut rows, mut row, mut col, mut cell): (
        usize,
        Vec<Vec<(usize, usize, Buf)>>,
        Vec<(usize, usize, Buf)>,
        usize,
        Option<(usize, usize, Buf)>,
    ) = (0, vec![], vec![], 0, None);
    let mut open: Vec<RawFact> = vec![];
    let mut ctx: FxHashMap<String, Context> = FxHashMap::default();
    if let Some(i) = memmem::find(b, b"<body") {
        pos = i;
    }

    macro_rules! tgt {
        () => {
            if let Some(c) = cell.as_mut() {
                &mut c.2
            } else {
                &mut buf
            }
        };
    }
    macro_rules! endsup {
        () => {
            if !sup.is_empty() {
                let m = markers(&sup);
                let t = tgt!();
                if m.is_empty() {
                    t.push(&sup, cur);
                } else {
                    if t.chars == 0 && depth == 0 {
                        first_sup = Some(m[0].clone());
                    }
                    for x in &m {
                        t.push(&format!("({x})"), cur);
                    }
                    t.marks.extend(m);
                }
                sup.clear();
            }
        };
    }
    macro_rules! flush {
        () => {
            endsup!();
            buf.trim();
            if buf.chars > 0 {
                raws.push(Raw::Text(std::mem::take(&mut buf), first_sup.take()));
            } else {
                buf = Buf::default();
                first_sup = None;
            }
        };
    }

    while pos < b.len() {
        let lt = memchr(b'<', &b[pos..]).map_or(b.len(), |i| pos + i);
        if lt > pos && !cur.hide {
            let t = unescape(&html[pos..lt]);
            if cur.sup && markers(&format!("{sup}{t}")).len() + t.trim().is_empty() as usize > 0 {
                sup.push_str(&t);
            } else {
                endsup!();
                tgt!().push(&t, cur);
            }
        }
        if lt >= b.len() {
            break;
        }
        if b[lt..].starts_with(b"<!--") {
            pos = memmem::find(&b[lt..], b"-->").map_or(b.len(), |i| lt + i + 3);
            continue;
        }
        let gt = memchr(b'>', &b[lt..]).map_or(b.len() - 1, |i| lt + i);
        let tag = &html[lt + 1..gt];
        pos = gt + 1;
        let (close, selfc) = (tag.starts_with('/'), tag.ends_with('/'));
        let body = tag.trim_start_matches('/');
        let name = &body[..body.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(body.len())];
        let lname = if name.contains(':') { name.to_string() } else { name.to_ascii_lowercase() };
        if lname == "ix:header" && !close {
            let end = memmem::find(&b[pos..], b"</ix:header>").map_or(b.len(), |i| pos + i);
            contexts(&html[pos..end], &mut ctx);
            pos = (end + 12).min(b.len());
            continue;
        }
        let key = tag_key(&lname);
        // ---- style stack
        if !matches!(lname.as_str(), "br" | "hr" | "img" | "meta" | "link" | "input" | "col") && !selfc {
            if close {
                if let Some(i) = st.iter().rposition(|x| x.1 == key) {
                    if cur.sup && !st[i].0.sup {
                        endsup!();
                    }
                    cur = st[i].0;
                    st.truncate(i);
                }
            } else {
                st.push((cur, key));
                cur = match lname.as_str() {
                    "b" | "strong" => Style { bold: true, ..cur },
                    "i" | "em" => Style { ital: true, ..cur },
                    "sup" => Style { sup: true, ..cur },
                    _ => style(tag, cur),
                };
            }
        }
        if cur.hide {
            continue;
        }
        match lname.as_str() {
            "ix:nonFraction" if !close => {
                let g = |n| attr(tag, n).unwrap_or("").to_string();
                endsup!();
                let at = tgt!().s.len();
                if !selfc {
                    open.push(RawFact {
                        name: g("name"),
                        ctx: g("contextRef"),
                        unit: g("unitRef"),
                        scale: g("scale").parse().unwrap_or(0),
                        neg: g("sign") == "-",
                        span: (at, at),
                    });
                }
            }
            "ix:nonFraction" => {
                if let Some(mut f) = open.pop() {
                    let t = tgt!();
                    f.span.1 = t.s.trim_end().len();
                    while t.s[f.span.0.min(f.span.1)..f.span.1].starts_with(' ') {
                        f.span.0 += 1;
                    }
                    if f.span.1 > f.span.0 {
                        t.facts.push(f);
                    }
                }
            }
            "table" if !close && !selfc => {
                if depth == 0 {
                    flush!();
                    rows.clear();
                }
                depth += 1;
            }
            "table" if close => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    endsup!();
                    raws.push(Raw::Table(std::mem::take(&mut rows)));
                } else {
                    tgt!().push(" ", cur);
                }
            }
            "tr" if depth == 1 => {
                if close {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                    col = 0;
                }
            }
            "td" | "th" if depth == 1 => {
                if close {
                    endsup!();
                    if let Some(mut c) = cell.take() {
                        c.2.trim();
                        row.push(c);
                    }
                } else {
                    let n: usize = attr(tag, "colspan").and_then(|x| x.parse().ok()).unwrap_or(1);
                    if !selfc {
                        cell = Some((col, col + n - 1, Buf::default()));
                    }
                    col += n;
                }
            }
            "hr" if depth == 0 => {
                flush!();
                if tag.contains("page-break") || tag.contains("break-after") {
                    raws.push(Raw::Page);
                }
            }
            "br" => {
                endsup!();
                tgt!().push(" ", cur)
            }
            "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" => {
                if depth == 0 {
                    flush!();
                } else {
                    endsup!();
                    tgt!().push(" ", cur);
                }
            }
            _ => {}
        }
    }
    flush!();
    assemble(raws, ctx)
}
fn tag_key(s: &str) -> u64 {
    s.bytes().fold(1469598103934665603, |h, b| (h ^ b as u64).wrapping_mul(1099511628211))
}

fn contexts(h: &str, out: &mut FxHashMap<String, Context>) {
    let inner = |s: &str, t: &str| -> Option<String> {
        let i = s.find(&format!("{t}>"))?;
        let r = &s[i + t.len() + 1..];
        Some(r[..r.find('<')?].trim().to_string())
    };
    let mut r = h;
    while let Some(i) = r.find("context id=") {
        let s = &r[i..];
        let e = s.find("context>").unwrap_or(s.len());
        let c = &s[..e];
        let id = attr(&s[..s.find('>').unwrap_or(0)], "id").unwrap_or("").to_string();
        let mut x = Context {
            start: inner(c, "startDate"),
            end: inner(c, "endDate").or(inner(c, "instant")).unwrap_or_default(),
            dims: vec![],
        };
        let mut d = c;
        while let Some(j) = d.find("explicitMember ") {
            let t = &d[j..];
            let g = t.find('>').unwrap_or(0);
            let v = &t[g + 1..];
            x.dims.push((attr(&t[..g], "dimension").unwrap_or("").into(), v[..v.find('<').unwrap_or(0)].trim().into()));
            d = v;
        }
        if c.contains("typedMember ") {
            x.dims.push(("typed".into(), "typed".into()));
        }
        out.insert(id, x);
        r = &s[e..];
        if e == s.len() {
            break;
        }
    }
}

fn assemble(raws: Vec<Raw>, ctx: FxHashMap<String, Context>) -> Doc {
    // Running headers and footers repeat on every page. Drop short text that recurs once digits are ignored.
    let sig =
        |s: &str| -> String { s.chars().filter(|c| !c.is_ascii_digit()).collect::<String>().trim().to_lowercase() };
    let mut freq: FxHashMap<String, usize> = FxHashMap::default();
    let mut pages = 0;
    let near: Vec<bool> = {
        let n = raws.len();
        let pg: Vec<bool> = raws.iter().map(|r| matches!(r, Raw::Page)).collect();
        (0..n).map(|i| (i.saturating_sub(3)..(i + 4).min(n)).any(|j| pg[j])).collect()
    };
    for (i, r) in raws.iter().enumerate() {
        match r {
            Raw::Text(b, _) if b.s.len() < 140 && near[i] => *freq.entry(sig(&b.s)).or_default() += 1,
            Raw::Page => pages += 1,
            _ => {}
        }
    }
    let cut = (pages / 8).max(6);
    let mut d = Doc { ctx, ..Default::default() };
    for (i, r) in raws.into_iter().enumerate() {
        match r {
            Raw::Page => {}
            Raw::Text(b, fs) => {
                if b.s.len() < 140 && near[i] && b.facts.is_empty() && freq.get(&sig(&b.s)).is_some_and(|n| *n >= cut) {
                    continue;
                }
                add_text(&mut d, b, fs);
            }
            Raw::Table(rows) => add_table(&mut d, rows),
        }
    }
    link(&mut d);
    d
}
fn add_text(d: &mut Doc, b: Buf, first_sup: Option<String>) {
    let letters = b.s.chars().any(|c| c.is_alphabetic());
    let low = b.s.to_lowercase();
    let note = first_sup.or_else(|| note_start(&b.s));
    let kind = if let Some(m) = note {
        Kind::Note(m)
    } else if letters
        && b.s.len() <= 200
        && !b.s.ends_with(['.', ';', ','])
        && !unit_phrase(&b.s)
        && (b.bold * 10 >= b.chars * 9 || b.ital * 10 >= b.chars * 9)
    {
        let caps = b.s.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase());
        Kind::Heading(if low.starts_with("part i") || low.starts_with("item ") {
            1
        } else if caps || low.starts_with("note ") {
            2
        } else if b.bold * 10 >= b.chars * 9 && b.ital * 2 < b.chars {
            3
        } else {
            4
        })
    } else {
        Kind::Para
    };
    let s = d.text.len();
    let bi = d.blocks.len();
    d.text.push_str(&b.s);
    for f in b.facts {
        d.facts.push(mk(f, &b.s, s, None, bi));
    }
    d.blocks.push(Block { kind, span: (s, d.text.len()) });
    d.text.push_str("\n\n");
}
fn mk(f: RawFact, src: &str, off: usize, cell: Option<(usize, usize, usize, usize)>, block: usize) -> Fact {
    Fact {
        raw: src[f.span.0..f.span.1].to_string(),
        name: f.name,
        ctx: f.ctx,
        unit: f.unit,
        scale: f.scale,
        neg: f.neg,
        span: (off + f.span.0, off + f.span.1),
        cell,
        block,
    }
}
fn add_table(d: &mut Doc, rows: Vec<Vec<(usize, usize, Buf)>>) {
    let rows: Vec<Vec<(usize, usize, Buf)>> = rows
        .into_iter()
        .map(|r| r.into_iter().filter(|c| c.2.chars > 0).collect::<Vec<_>>())
        .filter(|r| !r.is_empty())
        .collect();
    if rows.is_empty() {
        return;
    }
    // Layout tables: "(1) | text" footnotes and "• | text" bullets are prose, not data.
    let lay = |r: &Vec<(usize, usize, Buf)>| {
        r.len() == 2
            && r[1].2.s.len() > 15
            && !is_number(&r[1].2.s)
            && (r[0].2.s == "•"
                || r[0].2.s == "–"
                || r[0].2.s == "◦"
                || markers(&r[0].2.s).len() == 1
                || r[0].2.s.trim_end_matches('.').parse::<u8>().is_ok())
    };
    if rows.iter().all(|r| lay(r) || (r.len() == 1 && rows.len() > 1 && !is_number(&r[0].2.s))) && rows.iter().any(lay)
        || rows.iter().all(|r| r.len() == 1)
    {
        for r in rows {
            let m = if r.len() == 2 { markers(&r[0].2.s).first().cloned() } else { None };
            let mut b = Buf::default();
            for (_, _, c) in r {
                if b.chars > 0 {
                    b.s.push(' ');
                }
                let o = b.s.len();
                b.s.push_str(&c.s);
                b.chars += c.chars;
                b.bold += c.bold;
                b.ital += c.ital;
                b.marks.extend(c.marks);
                for mut f in c.facts {
                    f.span.0 += o;
                    f.span.1 += o;
                    b.facts.push(f);
                }
            }
            add_text(d, b, m);
        }
        return;
    }
    let bi = d.blocks.len();
    let s = d.text.len();
    let mut t = Table::default();
    let mut seen_data = false;
    for (ri, r) in rows.into_iter().enumerate() {
        let rs = d.text.len();
        let mut cells: Vec<Cell> = vec![];
        let mut glue = false;
        for (c0, c1, b) in r {
            // Filers split "$ | 307,003 | )" over three cells. Glue those back into one value.
            let tail = matches!(b.s.as_str(), ")" | "%" | ")%" | "%)" | ") %" | "x");
            let sym = matches!(b.s.as_str(), "$" | "€" | "£" | "¥" | "$(" | "(" | "R$");
            let markonly = b.s.len() <= 12 && !b.marks.is_empty() && markers(&b.s).len() == b.marks.len();
            if (glue || tail || markonly) && !cells.is_empty() {
                let o = d.text.len();
                d.text.push_str(&b.s);
                let l = cells.last_mut().unwrap();
                l.c1 = c1;
                l.span.1 = d.text.len();
                l.marks.extend(b.marks);
                for f in b.facts {
                    d.facts.push(mk(f, &b.s, o, Some((bi, ri, l.c0, c1)), bi));
                }
            } else {
                if !cells.is_empty() || c0 > 0 {
                    d.text.push_str(if cells.is_empty() { "| " } else { " | " });
                }
                let o = d.text.len();
                d.text.push_str(&b.s);
                cells.push(Cell { c0, c1, span: (o, d.text.len()), marks: b.marks });
                for f in b.facts {
                    d.facts.push(mk(f, &b.s, o, Some((bi, ri, c0, c1)), bi));
                }
            }
            glue = sym;
        }
        let body: Vec<&Cell> = cells.iter().filter(|c| c.c0 > 0).collect();
        let txt = |c: &Cell| &d.text[c.span.0..c.span.1];
        let num = body.iter().filter(|c| is_number(txt(c))).count();
        let lab = cells.first().is_some_and(|c| c.c0 == 0);
        let dated = body.iter().any(|c| {
            let x = txt(c);
            is_year(x.trim()) || has_date(x)
        });
        let kind = if num > 0 && !(dated && !lab) {
            RowKind::Data
        } else if body.is_empty() {
            if seen_data || !unit_phrase(txt(&cells[0])) {
                RowKind::Section
            } else {
                RowKind::Header
            }
        } else if !seen_data || (dated && num == 0) || !lab {
            RowKind::Header
        } else {
            RowKind::Data
        };
        seen_data |= kind == RowKind::Data;
        t.rows.push(Row { kind, span: (rs, d.text.len()), cells });
        d.text.push('\n');
    }
    // A label-only row above the first header row is part of the header, not a section.
    if let Some(h) = t.rows.iter().position(|r| r.kind == RowKind::Header) {
        if t.rows[..h].iter().all(|r| r.kind == RowKind::Section) {
            for r in &mut t.rows[..h] {
                r.kind = RowKind::Header;
            }
        }
    }
    d.blocks.push(Block { kind: Kind::Table(t), span: (s, d.text.len() - 1) });
    d.text.push('\n');
}
fn has_date(x: &str) -> bool {
    let l = x.to_lowercase();
    [
        "january",
        "february",
        "march",
        "april",
        "may ",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
        "ended",
        "fiscal",
    ]
    .iter()
    .any(|m| l.contains(m))
        || l.split(|c: char| !c.is_ascii_digit()).any(is_year)
}
/// Attach titles, unit captions and footnotes to each table.
fn link(d: &mut Doc) {
    let mut prev: Option<(usize, Option<Span>, usize)> = None; // a table right after another inherits its unit
    for i in 0..d.blocks.len() {
        if !matches!(d.blocks[i].kind, Kind::Table(_)) {
            continue;
        }
        let mut lead = vec![];
        for j in (i.saturating_sub(4)..i).rev() {
            let t = &d.text[d.blocks[j].span.0..d.blocks[j].span.1];
            match &d.blocks[j].kind {
                Kind::Heading(_) => {
                    lead.push(j);
                }
                Kind::Para
                    if t.len() <= 220 || (t.len() <= 700 && t.ends_with(':')) || unit_phrase(t) && t.len() <= 700 =>
                {
                    lead.push(j)
                }
                _ => break,
            }
            if lead.len() >= 4 {
                break;
            }
        }
        lead.reverse();
        let mut notes = vec![];
        for j in i + 1..d.blocks.len() {
            match &d.blocks[j].kind {
                Kind::Note(m) => notes.push((m.clone(), j)),
                Kind::Para if !notes.is_empty() && d.text.as_bytes()[d.blocks[j].span.0].is_ascii_lowercase() => {}
                _ => break,
            }
        }
        let text = &d.text;
        let Kind::Table(t) = &d.blocks[i].kind else { unreachable!() };
        let unit = t
            .rows
            .iter()
            .take_while(|r| r.kind != RowKind::Data)
            .flat_map(|r| &r.cells)
            .map(|c| c.span)
            .find(|s| unit_phrase(&text[s.0..s.1]))
            .or_else(|| lead.iter().rev().map(|j| d.blocks[*j].span).find(|s| unit_phrase(&text[s.0..s.1])));
        let Kind::Table(t) = &mut d.blocks[i].kind else { unreachable!() };
        t.lead = lead;
        t.notes = notes;
        t.unit = unit.or(prev.filter(|p| i - p.0 <= 1 + p.2).and_then(|p| p.1));
        prev = Some((i, t.unit, t.notes.len() + 1));
    }
}

/// The pieces a reader needs to interpret one table fact, as spans in the source text.
#[derive(Debug, Default, Clone)]
pub struct Needs {
    pub label: Vec<Span>,
    pub period: Vec<Span>,
    pub unit: Vec<Span>,
    pub notes: Vec<Span>,
    pub title: Vec<Span>,
}
pub fn needs(d: &Doc, f: &Fact) -> Option<Needs> {
    let (b, r, c0, c1) = f.cell?;
    let Kind::Table(t) = &d.blocks[b].kind else { return None };
    let row = t.rows.get(r)?;
    let mut n = Needs::default();
    let mut marks: Vec<&String> = vec![];
    if let Some(l) = row.cells.first().filter(|c| c.c0 == 0) {
        n.label.push(l.span);
        marks.extend(&l.marks);
    }
    for c in &row.cells {
        if c.c0 <= c1 && c0 <= c.c1 {
            marks.extend(&c.marks);
        }
    }
    if let Some(s) = section_row(t, r) {
        n.label.push(t.rows[s].span);
        marks.extend(t.rows[s].cells.iter().flat_map(|c| &c.marks));
    }
    for h in header_rows(t, r) {
        for c in &t.rows[h].cells {
            if c.c0 > 0 && c.c0 <= c1 && c0 <= c.c1 {
                n.period.push(c.span);
                marks.extend(&c.marks);
            }
        }
    }
    n.unit.extend(t.unit);
    marks.sort();
    marks.dedup();
    for m in marks {
        if let Some(x) = t.notes.iter().find(|x| x.0 == *m) {
            n.notes.push(d.blocks[x.1].span);
        }
    }
    n.title.extend(
        t.lead.iter().filter(|j| matches!(d.blocks[**j].kind, Kind::Heading(_))).map(|j| d.blocks[*j].span).last(),
    );
    Some(n)
}
/// The label-only row ("Net sales:") that row `r` belongs to.
pub fn section_row(t: &Table, r: usize) -> Option<usize> {
    (0..r).rev().take_while(|i| t.rows[*i].kind != RowKind::Header).find(|i| t.rows[*i].kind == RowKind::Section)
}
/// Header rows that govern row `r`: the closest contiguous run of header rows above it.
pub fn header_rows(t: &Table, r: usize) -> Vec<usize> {
    let mut i = r;
    while i > 0 && t.rows[i - 1].kind != RowKind::Header {
        i -= 1;
    }
    let mut o = vec![];
    while i > 0 && t.rows[i - 1].kind == RowKind::Header {
        i -= 1;
        o.push(i);
    }
    o.reverse();
    o
}
