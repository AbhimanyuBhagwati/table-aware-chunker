//! Four chunkers over one parsed document. All emit the same text rendering, so a score difference
//! comes from where the boundaries fall and which context travels with each piece.
use crate::parse::*;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Chunk {
    pub text: String,
    #[serde(skip)]
    pub cover: Vec<Span>,
    pub tokens: usize,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bind {
    pub title: bool,
    pub unit: bool,
    pub header: bool,
    pub notes: bool,
    /// Also write the table's unit at the end of every money row
    pub inline: bool,
}
impl Bind {
    pub const ALL: Bind = Bind { title: true, unit: true, header: true, notes: true, inline: false };
    pub const NONE: Bind = Bind { title: false, unit: false, header: false, notes: false, inline: false };
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Method {
    Fixed,
    Recursive,
    TableRows,
    Bound(Bind),
}
pub const METHODS: [(&str, Method); 9] = [
    ("fixed", Method::Fixed),
    ("recursive", Method::Recursive),
    ("table-rows", Method::TableRows),
    ("bound", Method::Bound(Bind::ALL)),
    ("bound-title", Method::Bound(Bind { title: false, ..Bind::ALL })),
    ("bound-unit", Method::Bound(Bind { unit: false, ..Bind::ALL })),
    ("bound-header", Method::Bound(Bind { header: false, ..Bind::ALL })),
    ("bound-notes", Method::Bound(Bind { notes: false, ..Bind::ALL })),
    ("bound+inline", Method::Bound(Bind { inline: true, ..Bind::ALL })),
];

/// Cheap token estimate: words cost one token per six letters, digits one per digit (Qwen splits digits), symbols one each.
pub fn tokens(s: &str) -> usize {
    let (mut n, mut run) = (0usize, 0usize);
    for c in s.chars() {
        if c.is_alphabetic() {
            run += 1;
        } else {
            if run > 0 {
                n += 1 + (run - 1) / 6;
                run = 0;
            }
            if !c.is_whitespace() {
                n += 1;
            }
        }
    }
    if run > 0 {
        n += 1 + (run - 1) / 6;
    }
    n
}
fn mk(d: &Doc, s: usize, e: usize) -> Chunk {
    let t = &d.text[s..e];
    Chunk { text: t.trim().to_string(), cover: vec![(s, e)], tokens: tokens(t) }
}

pub fn chunk(d: &Doc, m: Method, n: usize) -> Vec<Chunk> {
    let mut v = match m {
        Method::Fixed => fixed(d, n),
        Method::Recursive => recursive(d, n),
        Method::TableRows => structured(d, n, None),
        Method::Bound(b) => structured(d, n, Some(b)),
    };
    v.retain(|c| !c.text.is_empty());
    v
}
/// Sliding window over whitespace-separated words with 12.5% overlap.
fn fixed(d: &Doc, n: usize) -> Vec<Chunk> {
    let mut w: Vec<(usize, usize, usize)> = vec![];
    let mut s = None;
    for (i, c) in d.text.char_indices() {
        if c.is_whitespace() {
            if let Some(a) = s.take() {
                w.push((a, i, tokens(&d.text[a..i])));
            }
        } else if s.is_none() {
            s = Some(i);
        }
    }
    if let Some(a) = s {
        w.push((a, d.text.len(), tokens(&d.text[a..])));
    }
    let (mut o, mut i) = (vec![], 0);
    while i < w.len() {
        let (mut j, mut t) = (i, 0);
        while j < w.len() && (t + w[j].2 <= n || j == i) {
            t += w[j].2;
            j += 1;
        }
        o.push(mk(d, w[i].0, w[j - 1].1));
        if j == w.len() {
            break;
        }
        let (mut k, mut b) = (j, 0);
        while k > i + 1 && b + w[k - 1].2 <= n / 8 {
            k -= 1;
            b += w[k].2;
        }
        i = k;
    }
    o
}
/// The usual recursive splitter: paragraphs, then lines, then sentences, then words, merged greedily with overlap.
fn recursive(d: &Doc, n: usize) -> Vec<Chunk> {
    fn atoms(t: &str, s: usize, e: usize, n: usize, lvl: usize, o: &mut Vec<(usize, usize, usize)>) {
        let k = tokens(&t[s..e]);
        if k <= n || lvl >= 4 {
            if k > 0 {
                o.push((s, e, k));
            }
            return;
        }
        let sep = ["\n\n", "\n", ". ", " "][lvl];
        let mut a = s;
        while let Some(i) = t[a..e].find(sep) {
            let z = a + i + sep.len();
            atoms(t, a, z, n, lvl + 1, o);
            a = z;
        }
        if a < e {
            atoms(t, a, e, n, lvl + 1, o);
        }
    }
    let mut a = vec![];
    atoms(&d.text, 0, d.text.len(), n, 0, &mut a);
    let (mut o, mut i) = (vec![], 0);
    while i < a.len() {
        let (mut j, mut t) = (i, 0);
        while j < a.len() && (t + a[j].2 <= n || j == i) {
            t += a[j].2;
            j += 1;
        }
        o.push(mk(d, a[i].0, a[j - 1].1));
        if j == a.len() {
            break;
        }
        let (mut k, mut b) = (j, 0);
        while k > i + 1 && b + a[k - 1].2 <= n / 8 {
            k -= 1;
            b += a[k].2;
        }
        i = k;
    }
    o
}
struct Acc<'a> {
    d: &'a Doc,
    t: String,
    c: Vec<Span>,
    n: usize,
}
impl Acc<'_> {
    fn add(&mut self, s: Span) {
        if self.c.contains(&s) {
            return;
        }
        let x = &self.d.text[s.0..s.1];
        self.n += tokens(x);
        self.t.push_str(x);
        self.t.push('\n');
        self.c.push(s);
    }
}
/// The scale word of a unit caption: "(In millions, except per share amounts)" gives "millions".
pub fn scale_word(t: &str) -> Option<&'static str> {
    let l = t.to_lowercase();
    ["thousands", "millions", "billions"]
        .into_iter()
        .filter_map(|w| l.find(w).or(l.find(&w[..w.len() - 1])).map(|i| (i, w)))
        .min()
        .map(|x| x.1)
}
/// Rows the caption does not apply to: shares, per-share amounts, percentages, rates and counts.
pub fn is_money_row(t: &str) -> bool {
    let l = t.to_lowercase();
    ![
        "per share",
        "%",
        "percent",
        "ratio",
        " rate",
        "shares",
        "number of",
        "years",
        "headcount",
        "employees",
        "basic",
        "dilut",
        "per common",
        "per unit",
        "par value",
        "price",
    ]
    .iter()
    .any(|w| l.contains(w))
        && !t.split('|').any(|c| {
            let c = c.trim().trim_start_matches(['$', '(']).trim_end_matches(')');
            c.split_once('.').is_some_and(|(a, b)| {
                b.len() == 2
                    && b.bytes().all(|x| x.is_ascii_digit())
                    && a.bytes().all(|x| x.is_ascii_digit() || x == b',')
            })
        })
}
/// Block-aware packing. `bind = None` keeps rows whole but carries no context (the common "table-aware" splitter).
/// With `bind`, every piece of a table also carries its title, unit, header rows and the footnotes its rows cite.
fn structured(d: &Doc, n: usize, bind: Option<Bind>) -> Vec<Chunk> {
    let mut out = vec![];
    let mut path: Vec<(u8, Span)> = vec![];
    let mut a = Acc { d, t: String::new(), c: vec![], n: 0 };
    let mut body = false;
    macro_rules! flush {
        () => {
            if body {
                out.push(Chunk {
                    tokens: a.n,
                    text: std::mem::take(&mut a.t).trim_end().to_string(),
                    cover: std::mem::take(&mut a.c),
                });
            }
            a.t.clear();
            a.c.clear();
            a.n = 0;
            body = false;
        };
    }
    let b = bind.unwrap_or(Bind::NONE);
    // Blocks that a bound table will carry itself are not repeated as loose prose.
    let mut owned = vec![false; d.blocks.len()];
    if bind.is_some() {
        for x in &d.blocks {
            if let Kind::Table(t) = &x.kind {
                for (_, j) in &t.notes {
                    owned[*j] = b.notes;
                }
            }
        }
    }
    for (bi, x) in d.blocks.iter().enumerate() {
        match &x.kind {
            Kind::Heading(l) => {
                if bind.is_some() || a.n + tokens(&d.text[x.span.0..x.span.1]) > n {
                    flush!();
                }
                path.retain(|p| p.0 < *l);
                path.push((*l, x.span));
                if bind.is_none() {
                    a.add(x.span);
                    body = true;
                }
            }
            Kind::Para | Kind::Note(_) => {
                if owned[bi] {
                    continue;
                }
                let k = tokens(&d.text[x.span.0..x.span.1]);
                if a.n + k > n {
                    flush!();
                }
                if bind.is_some() && b.title && a.n == 0 {
                    for p in &path {
                        a.add(p.1);
                    }
                }
                if k <= n {
                    a.add(x.span);
                    body = true;
                } else {
                    // long paragraph: cut at sentence ends
                    let mut s = x.span.0;
                    while s < x.span.1 {
                        let mut e = s;
                        while e < x.span.1 {
                            let z = d.text[e..x.span.1].find(". ").map_or(x.span.1, |i| e + i + 2);
                            if e > s && a.n + tokens(&d.text[s..z]) > n {
                                break;
                            }
                            e = z;
                        }
                        a.add((s, e));
                        body = true;
                        s = e;
                        if s < x.span.1 {
                            flush!();
                            if bind.is_some() && b.title {
                                for p in &path {
                                    a.add(p.1);
                                }
                            }
                        }
                    }
                }
            }
            Kind::Table(t) => {
                let size = tokens(&d.text[x.span.0..x.span.1]);
                let Some(b) = bind else {
                    // rows stay whole, nothing else does
                    if a.n + size > n {
                        flush!();
                    }
                    if size <= n {
                        a.add(x.span);
                        body = true;
                        continue;
                    }
                    for r in &t.rows {
                        if a.n + tokens(&d.text[r.span.0..r.span.1]) > n {
                            flush!();
                        }
                        a.add(r.span);
                        body = true;
                    }
                    flush!();
                    continue;
                };
                flush!();
                let note_span = |rows: &[usize]| -> Vec<Span> {
                    if !b.notes {
                        return vec![];
                    }
                    let mut all = rows.to_vec();
                    all.extend(rows.iter().filter_map(|r| section_row(t, *r)));
                    let mut v: Vec<usize> = all
                        .iter()
                        .flat_map(|r| &t.rows[*r].cells)
                        .flat_map(|c| &c.marks)
                        .filter_map(|m| t.notes.iter().find(|x| x.0 == *m).map(|x| x.1))
                        .collect();
                    v.sort();
                    v.dedup();
                    v.into_iter().map(|j| d.blocks[j].span).collect()
                };
                let tk = |s: Span| tokens(&d.text[s.0..s.1]);
                let mut i = 0;
                let total = t.rows.len();
                let mut orphan: Vec<bool> = vec![true; t.notes.len()];
                while i < total {
                    if t.rows[i..].iter().all(|r| r.kind != RowKind::Data) && i > 0 {
                        break;
                    }
                    if b.title {
                        for p in &path {
                            a.add(p.1);
                        }
                        for j in &t.lead {
                            if Some(d.blocks[*j].span) != t.unit {
                                a.add(d.blocks[*j].span);
                            }
                        }
                    }
                    if b.unit {
                        if let Some(u) = t.unit {
                            if !x_contains(x.span, u) {
                                a.add(u);
                            }
                        }
                    }
                    let first = (i..total).find(|r| t.rows[*r].kind == RowKind::Data).unwrap_or(i);
                    let hdr = header_rows(t, first);
                    let mut rows: Vec<usize> = vec![];
                    if b.header {
                        for h in &hdr {
                            a.add(t.rows[*h].span);
                            rows.push(*h);
                        }
                        if let Some(u) = t.unit {
                            if b.unit && x_contains(x.span, u) && !hdr.iter().any(|h| x_contains(t.rows[*h].span, u)) {
                                a.add(u);
                            }
                        }
                    }
                    // Repeat the section label ("Net sales:") when a split lands inside its rows.
                    if b.header && i > 0 && t.rows[i].kind == RowKind::Data {
                        if let Some(s) = section_row(t, i) {
                            a.add(t.rows[s].span);
                        }
                    }
                    let start = i;
                    let mut notes = note_span(&rows);
                    let mut nt: usize = notes.iter().map(|s| tk(*s)).sum();
                    while i < total {
                        let r = &t.rows[i];
                        if i > first && r.kind == RowKind::Header && hdr.last().is_some_and(|h| *h < i) {
                            break;
                        }
                        if b.header && hdr.contains(&i) {
                            i += 1;
                            continue;
                        }
                        rows.push(i);
                        let nn = note_span(&rows);
                        let nnt: usize = nn.iter().map(|s| tk(*s)).sum();
                        if i > start && i > first && a.n + tk(r.span) + nnt > n {
                            rows.pop();
                            break;
                        }
                        a.add(r.span);
                        body = true;
                        notes = nn;
                        nt = nnt;
                        i += 1;
                        if let (true, RowKind::Data, Some(u)) = (b.inline, r.kind, t.unit) {
                            let tx = &d.text[r.span.0..r.span.1];
                            if let Some(w) = scale_word(&d.text[u.0..u.1]).filter(|_| is_money_row(tx)) {
                                a.t.truncate(a.t.trim_end().len());
                                a.t.push_str(&format!(" | in {w}\n"));
                                a.n += 3;
                            }
                        }
                    }
                    let _ = nt;
                    for s in notes {
                        a.add(s);
                        for (k, (_, j)) in t.notes.iter().enumerate() {
                            if d.blocks[*j].span == s {
                                orphan[k] = false;
                            }
                        }
                    }
                    flush!();
                }
                // Footnotes no row cites are still emitted, so nothing in the filing is lost.
                if b.notes {
                    for (k, (_, j)) in t.notes.iter().enumerate() {
                        if orphan[k] {
                            let s = d.blocks[*j].span;
                            if a.n + tk(s) > n {
                                flush!();
                            }
                            if a.n == 0 {
                                for p in &path {
                                    a.add(p.1);
                                }
                            }
                            a.add(s);
                            body = true;
                        }
                    }
                }
            }
        }
    }
    flush!();
    let _ = body;
    out
}
fn x_contains(o: Span, i: Span) -> bool {
    o.0 <= i.0 && i.1 <= o.1
}
pub fn covers(c: &Chunk, s: Span) -> bool {
    c.cover.iter().any(|x| x_contains(*x, s))
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Intact {
    pub label: bool,
    pub period: bool,
    pub unit: bool,
    pub notes: bool,
    pub title: bool,
}
impl Intact {
    pub fn all(&self) -> bool {
        self.label && self.period && self.unit && self.notes
    }
}
/// Does this chunk hold everything needed to read the fact? `None` when the fact itself is absent.
pub fn intact(c: &Chunk, f: &Fact, n: &Needs) -> Option<Intact> {
    covers(c, f.span).then(|| {
        let a = |v: &[Span]| v.iter().all(|s| covers(c, *s));
        Intact { label: a(&n.label), period: a(&n.period), unit: a(&n.unit), notes: a(&n.notes), title: a(&n.title) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const H: &str = r#"<html><body><div><span style="font-weight:700">Segment results</span></div><div>(In millions)</div>
    <table><tr><td colspan="1"></td><td colspan="1">2025</td><td colspan="1">2024</td></tr>
    <tr><td>Americas <span style="position:relative;top:-3pt">(1)</span></td><td><ix:nonFraction name="x:Rev" contextRef="a" unitRef="usd" scale="6" id="1">100</ix:nonFraction></td><td>90</td></tr>
    <tr><td>Europe</td><td>(<ix:nonFraction name="x:Rev" contextRef="b" unitRef="usd" scale="6" sign="-" id="2">50</ix:nonFraction>)</td><td>40</td></tr></table>
    <div>(1) Includes Canada and Latin America.</div><div>Ordinary closing paragraph, long enough to be prose.</div></body></html>"#;
    #[test]
    fn binds_header_unit_and_note() {
        let d = parse(H);
        assert_eq!(d.facts.len(), 2);
        assert_eq!(d.facts[1].value(), Some(-50e6));
        let n = needs(&d, &d.facts[0]).unwrap();
        let g = |s: &Vec<Span>| s.iter().map(|x| &d.text[x.0..x.1]).collect::<Vec<_>>().join("/");
        assert_eq!(g(&n.period), "2025");
        assert_eq!(g(&n.unit), "(In millions)");
        assert!(g(&n.notes).contains("Canada"));
        assert!(g(&n.label).starts_with("Americas"));
        for c in chunk(&d, Method::Bound(Bind::ALL), 30) {
            for f in &d.facts {
                if let Some(i) = intact(&c, f, &needs(&d, f).unwrap()) {
                    assert!(i.all(), "{c:?}");
                }
            }
        }
    }
    #[test]
    fn unit_is_written_only_on_money_rows() {
        assert_eq!(scale_word("(In thousands, except per share; totals in millions)"), Some("thousands"));
        assert!(is_money_row("Net sales | $391,035 | 383,285"));
        assert!(!is_money_row("Earnings | $3.25 | $3.10"));
        assert!(!is_money_row("Gross margin % | 46.2"));
        let d = parse(H);
        let c = chunk(&d, Method::Bound(Bind { inline: true, ..Bind::ALL }), 512);
        assert!(c.iter().any(|c| c.text.contains("90 | in millions")), "{c:?}");
    }
    #[test]
    fn no_text_is_lost() {
        let d = parse(H);
        for (name, m) in METHODS {
            for n in [16, 64, 512] {
                let cs = chunk(&d, m, n);
                for f in &d.facts {
                    assert!(cs.iter().any(|c| covers(c, f.span)), "{name} {n} lost a fact");
                }
            }
        }
    }
}
