//! Follows one real table through the parser and the chunker, and prints every step as JSON. Used by the video lessons.
use chunker::{chunk::*, parse::*};
use serde_json::json;
fn main() {
    let f = std::env::args().nth(1).unwrap_or("data/sec/AAPL.htm".into());
    let key = std::env::args().nth(2).unwrap_or("iPhone".into());
    let html = std::fs::read_to_string(&f).unwrap();
    let t0 = std::time::Instant::now();
    let d = parse(&html);
    let ms = t0.elapsed().as_secs_f64() * 1e3;
    let tags = html.bytes().filter(|b| *b == b'<').count();
    let tx = |s: Span| d.text[s.0..s.1].to_string();
    // the first table with notes whose label column contains the key
    let bi = (0..d.blocks.len())
        .find(|i| matches!(&d.blocks[*i].kind, Kind::Table(t) if !t.notes.is_empty() && t.rows.iter().any(|r| tx(r.span).starts_with(&key)) && d.facts.iter().any(|f| f.cell.is_some_and(|c| c.0 == *i))))
        .unwrap();
    let Kind::Table(t) = &d.blocks[bi].kind else { unreachable!() };
    let rows: Vec<_> = t
        .rows
        .iter()
        .map(|r| json!({"kind":format!("{:?}",r.kind),"tokens":tokens(&tx(r.span)),"cells":r.cells.iter().map(|c| json!([c.c0,c.c1,tx(c.span),c.marks])).collect::<Vec<_>>()}))
        .collect();
    let fact = d.facts.iter().find(|x| x.cell.is_some_and(|c| c.0 == bi) && html.contains(&format!(">{}<", x.raw))).unwrap();
    let n = needs(&d, fact).unwrap();
    let z = |v: &Vec<Span>| v.iter().map(|s| tx(*s)).collect::<Vec<_>>();
    let ctx = &d.ctx[&fact.ctx];
    let i = html.find(&format!(">{}<", fact.raw)).unwrap();
    let a = html[..i].rfind("<tr").unwrap();
    let e = i + html[i..].find("</tr>").unwrap() + 5;
    let chunks = |n: usize, m: Method| {
        chunk(&d, m, n).into_iter().filter(|c| c.cover.iter().any(|s| s.0 >= d.blocks[bi].span.0 && s.1 <= d.blocks[bi].span.1 + 1 || s.0 < d.blocks[bi].span.1 && s.1 > d.blocks[bi].span.0)).map(|c| json!({"tokens":c.tokens,"text":c.text})).collect::<Vec<_>>()
    };
    let mut kinds = std::collections::BTreeMap::new();
    for b in &d.blocks {
        *kinds.entry(match &b.kind { Kind::Heading(_) => "heading", Kind::Para => "paragraph", Kind::Note(_) => "note", Kind::Table(_) => "table" }).or_insert(0) += 1;
    }
    println!("{}", serde_json::to_string_pretty(&json!({
        "file":f,"html_bytes":html.len(),"tags":tags,"text_bytes":d.text.len(),"parse_ms":ms,"facts":d.facts.len(),"kinds":kinds,
        "row_html":&html[a..e],"rows":rows,"lead":t.lead.iter().map(|j| tx(d.blocks[*j].span)).collect::<Vec<_>>(),
        "unit":t.unit.map(tx),"notes":t.notes.iter().map(|x| (x.0.clone(),tx(d.blocks[x.1].span))).collect::<Vec<_>>(),
        "fact":json!({"name":fact.name,"ctx":fact.ctx,"unit":fact.unit,"scale":fact.scale,"raw":fact.raw,"value":fact.value(),"cell":fact.cell,"start":ctx.start,"end":ctx.end,"dims":ctx.dims}),
        "needs":json!({"label":z(&n.label),"period":z(&n.period),"unit":z(&n.unit),"notes":z(&n.notes),"title":z(&n.title)}),
        "bound256":chunks(256,Method::Bound(Bind::ALL)),"bound160":chunks(160,Method::Bound(Bind::ALL)),"recursive256":chunks(256,Method::Recursive),"fixed160":chunks(160,Method::Fixed)
    })).unwrap());
}
