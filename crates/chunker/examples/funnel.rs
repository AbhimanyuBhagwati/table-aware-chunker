//! How many tagged facts survive each filter on the way to a question. Mirrors `qa::questions`.
use chunker::parse::*;
fn main() {
    let names = ["tagged facts", "in a table, parsed", "US dollars", "in thousands or more", "at least 3 digits", "at most one segment", "label and column found", "standard US-GAAP name", "full year or year end"];
    let mut c = [0usize; 9];
    let days = |s: &str| { let p: Vec<i64> = s.split('-').map(|x| x.parse().unwrap_or(1)).collect(); let (y, m) = if p[1] <= 2 { (p[0] - 1, p[1] + 9) } else { (p[0], p[1] - 3) }; 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + p[2] };
    for e in std::fs::read_dir("data/sec").unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_none_or(|x| x != "htm") { continue; }
        let d = parse(&std::fs::read_to_string(p).unwrap());
        for f in &d.facts {
            c[0] += 1;
            let (Some(n), Some(x), Some(_)) = (needs(&d, f), d.ctx.get(&f.ctx), f.value()) else { continue };
            c[1] += 1;
            let t = [f.unit.eq_ignore_ascii_case("usd"), f.scale >= 3, f.raw.chars().filter(|c| c.is_ascii_digit()).count() >= 3, x.dims.len() <= 1, !n.label.is_empty() && !n.period.is_empty(), x.dims.iter().all(|x| x.1.ends_with("Member")) && f.name.starts_with("us-gaap:"), x.start.as_ref().is_none_or(|s| (350..=380).contains(&(days(&x.end) - days(s))))];
            for (i, ok) in t.iter().enumerate() { if !ok { break; } c[i + 2] += 1; }
        }
    }
    println!("{}", serde_json::to_string(&names.iter().zip(c).collect::<Vec<_>>()).unwrap());
}
