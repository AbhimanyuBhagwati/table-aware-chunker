use chunker::{chunk::*, parse::*};
use clap::{Parser, Subcommand};
use rayon::prelude::*;
use std::path::PathBuf;
#[derive(Parser)]
struct A {
    #[command(subcommand)]
    c: C,
}
#[derive(Subcommand)]
enum C {
    /// Print how the parser understood some tables
    Inspect {
        file: PathBuf,
        #[arg(default_value_t = 4)]
        n: usize,
        #[arg(long, default_value_t = 0)]
        skip: usize,
    },
    /// Parser quality over every filing, checked against the XBRL period tags
    Audit {
        dir: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Check the unit that bound+inline writes on each row against the scale the filer tagged
    Units { dir: PathBuf },
    /// How often each chunker keeps a fact together with its context
    Intact {
        dir: PathBuf,
        #[arg(long, value_delimiter = ',', default_value = "256,512,1024")]
        n: Vec<usize>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Build the question set from the XBRL tags
    Questions {
        dir: PathBuf,
        #[arg(long, default_value_t = 6)]
        per: usize,
        #[arg(long, default_value_t = 11)]
        seed: u64,
        /// Leave out every concept that this earlier question set asks about in the same filing
        #[arg(long)]
        skip: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Retrieve, ask the local model, and grade every chunker on the same questions
    Qa {
        dir: PathBuf,
        #[arg(long)]
        questions: PathBuf,
        #[arg(long)]
        model: PathBuf,
        #[arg(long, value_delimiter = ',')]
        methods: Vec<String>,
        #[arg(long, default_value_t = 512)]
        n: usize,
        #[arg(long, default_value_t = 1500)]
        budget: usize,
        #[arg(long, default_value = "http://127.0.0.1:8100")]
        base: String,
        #[arg(long, default_value_t = 16)]
        conc: usize,
        #[arg(long)]
        oracle: bool,
        #[arg(long)]
        out: PathBuf,
    },
    /// Parse and chunk everything; report time and peak memory
    Speed {
        dir: PathBuf,
        #[arg(long, default_value_t = 0)]
        threads: usize,
    },
}
fn load(dir: &PathBuf) -> Vec<(String, String, Doc)> {
    let m: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();
    files(dir)
        .par_iter()
        .map(|p| {
            let t = name(p);
            let c = m
                .iter()
                .find(|x| x["ticker"] == t.as_str())
                .map(|x| x["name"].as_str().unwrap().to_string())
                .unwrap_or(t.clone());
            (t, c, parse(&std::fs::read_to_string(p).unwrap()))
        })
        .collect()
}
fn files(dir: &PathBuf) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|x| x.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "htm"))
        .collect();
    v.sort();
    v
}
fn name(p: &PathBuf) -> String {
    p.file_stem().unwrap().to_string_lossy().into()
}
fn main() -> anyhow::Result<()> {
    match A::parse().c {
        C::Inspect { file, n, skip } => {
            let d = parse(&std::fs::read_to_string(&file)?);
            let k = |f: &dyn Fn(&Kind) -> bool| d.blocks.iter().filter(|b| f(&b.kind)).count();
            println!(
                "chars {} blocks {} headings {} notes {} tables {} facts {} (in tables {}) contexts {}",
                d.text.len(),
                d.blocks.len(),
                k(&|x| matches!(x, Kind::Heading(_))),
                k(&|x| matches!(x, Kind::Note(_))),
                k(&|x| matches!(x, Kind::Table(_))),
                d.facts.len(),
                d.facts.iter().filter(|f| f.cell.is_some()).count(),
                d.ctx.len()
            );
            let g = |s: &Span| d.text[s.0..s.1].chars().take(110).collect::<String>();
            let mut seen = 0;
            for (bi, b) in d.blocks.iter().enumerate() {
                if let Kind::Table(t) = &b.kind {
                    let fs: Vec<&Fact> = d.facts.iter().filter(|f| f.cell.is_some_and(|c| c.0 == bi)).collect();
                    if fs.is_empty() || t.notes.is_empty() {
                        continue;
                    }
                    seen += 1;
                    if seen <= skip {
                        continue;
                    }
                    if seen > skip + n {
                        break;
                    }
                    println!("\n===== table block {bi}  unit={:?}", t.unit.as_ref().map(g));
                    for l in &t.lead {
                        println!("  lead[{:?}] {}", d.blocks[*l].kind, g(&d.blocks[*l].span));
                    }
                    for r in t.rows.iter().take(14) {
                        println!("  {:7} {}", format!("{:?}", r.kind), g(&r.span));
                    }
                    for (m, j) in &t.notes {
                        println!("  note[{m}] {}", g(&d.blocks[*j].span));
                    }
                    for f in [fs[0], fs[fs.len() / 2]] {
                        let x = needs(&d, f).unwrap();
                        let j = |v: &Vec<Span>| v.iter().map(&g).collect::<Vec<_>>().join(" / ");
                        println!(
                            "  FACT {} {:?} ctx={:?}\n     label={} | period={} | unit={} | notes={}",
                            f.name,
                            f.value(),
                            d.ctx.get(&f.ctx).map(|c| (&c.start, &c.end, &c.dims)),
                            j(&x.label),
                            j(&x.period),
                            j(&x.unit),
                            j(&x.notes)
                        );
                    }
                }
            }
        }
        C::Audit { dir, out } => {
            println!(
                "{:6} {:>7} {:>7} {:>6} {:>6} {:>6} {:>6} {:>7}",
                "filing", "facts", "intable", "label%", "head%", "unit%", "note%", "yr-ok%"
            );
            // per filing: facts, facts in tables, with label, with header, with unit, with notes, years checked, years right
            let rows: Vec<(String, [usize; 8])> = files(&dir)
                .par_iter()
                .map(|p| {
                    let d = parse(&std::fs::read_to_string(p).unwrap());
                    let mut c = [0usize; 8];
                    c[0] = d.facts.len();
                    for f in &d.facts {
                        let Some(n) = needs(&d, f) else { continue };
                        c[1] += 1;
                        for (k, v) in
                            [!n.label.is_empty(), !n.period.is_empty(), !n.unit.is_empty(), !n.notes.is_empty()]
                                .into_iter()
                                .enumerate()
                        {
                            c[2 + k] += v as usize;
                        }
                        // Does a year shown in the column header agree with the tagged period?
                        let digits = |s: &(usize, usize)| {
                            d.text[s.0..s.1]
                                .split(|c: char| !c.is_ascii_digit())
                                .filter(|x| x.len() == 4 && x.starts_with("20"))
                                .filter_map(|x| x.parse::<i32>().ok())
                                .collect::<Vec<_>>()
                        };
                        let years: Vec<i32> = n.period.iter().flat_map(digits).collect();
                        if let (false, Some(x)) = (years.is_empty(), d.ctx.get(&f.ctx)) {
                            let y: i32 = x.end[..4].parse().unwrap_or(0);
                            // a fiscal year that ends in January or February is named after the year before
                            let early = x.end[5..7].parse::<i32>().unwrap_or(12) <= 2;
                            c[6] += 1;
                            c[7] += years.iter().any(|v| *v == y || (*v == y - 1 && early)) as usize;
                        }
                    }
                    (name(p), c)
                })
                .collect();
            let mut t = [0usize; 8];
            let pct = |a: usize, b: usize| 100.0 * a as f64 / b.max(1) as f64;
            for (n, c) in &rows {
                t.iter_mut().zip(c).for_each(|(a, b)| *a += b);
                println!(
                    "{:6} {:7} {:7} {:6.1} {:6.1} {:6.1} {:6.1} {:7.1}",
                    n,
                    c[0],
                    c[1],
                    pct(c[2], c[1]),
                    pct(c[3], c[1]),
                    pct(c[4], c[1]),
                    pct(c[5], c[1]),
                    pct(c[7], c[6])
                );
            }
            let j = serde_json::json!({"facts":t[0],"in_tables":t[1],"label":pct(t[2],t[1]),"header":pct(t[3],t[1]),"unit":pct(t[4],t[1]),"footnoted":pct(t[5],t[1]),"years_checked":t[6],"years_right":pct(t[7],t[6])});
            println!("{j}");
            if let Some(p) = out {
                std::fs::write(p, j.to_string())?;
            }
        }

        C::Units { dir } => {
            let v: Vec<[usize; 6]> = files(&dir)
                .par_iter()
                .map(|p| {
                    let d = parse(&std::fs::read_to_string(p).unwrap());
                    let mut c = [0; 6];
                    for f in &d.facts {
                        let Some((b, r, ..)) = f.cell else { continue };
                        let Kind::Table(t) = &d.blocks[b].kind else { continue };
                        let usd = f.unit.eq_ignore_ascii_case("usd");
                        let tx = &d.text[t.rows[r].span.0..t.rows[r].span.1];
                        let w = t.unit.and_then(|u| scale_word(&d.text[u.0..u.1])).filter(|_| is_money_row(tx));
                        let s = match w {
                            Some("thousands") => 3,
                            Some("millions") => 6,
                            Some("billions") => 9,
                            _ => 0,
                        };
                        if usd && f.scale >= 3 {
                            c[0] += 1;
                            c[1] += (s > 0) as usize;
                            c[2] += (s == f.scale) as usize;
                        } else {
                            c[3] += 1;
                            c[4] += (s > 0) as usize;
                            c[5] += (s > 0 && s != f.scale) as usize;
                            if s > 0 && s != f.scale && c[5] % 100 == 1 && std::env::var("SHOW").is_ok() {
                                println!("{} {} {:?} {}", f.name, f.scale, w, tx.chars().take(120).collect::<String>());
                            }
                        }
                    }
                    c
                })
                .collect();
            let t = v.iter().fold([0; 6], |mut a, b| {
                for i in 0..6 {
                    a[i] += b[i];
                }
                a
            });
            println!(
                "{}",
                serde_json::json!({"scaled_money_facts":t[0],"written":t[1],"written_right":t[2],"other_facts":t[3],"other_written":t[4],"other_written_wrong":t[5]})
            );
        }
        C::Questions { dir, per, seed, skip, out } => {
            let d = load(&dir);
            let old: Vec<chunker::qa::Question> = skip
                .map(|p| anyhow::Ok(serde_json::from_str(&std::fs::read_to_string(p)?)?))
                .transpose()?
                .unwrap_or_default();
            let used = old.into_iter().map(|q| (q.filing, q.concept)).collect();
            let q = chunker::qa::questions(&d, per, seed, &used);
            println!(
                "{} questions, {} filings, footnoted {}, segment {}, prior-period {}",
                q.len(),
                d.len(),
                q.iter().filter(|x| x.has_note).count(),
                q.iter().filter(|x| x.dims > 0).count(),
                q.iter().filter(|x| x.prior).count()
            );
            for x in q.iter().step_by(q.len() / 8) {
                println!("  {} => {}", x.question, x.value);
            }
            chunker::qa::save(&out, &q)?;
        }
        C::Qa { dir, questions, model, methods, n, budget, base, conc, oracle, out } => {
            use chunker::qa::{ci, save, Question, Run};
            let docs = load(&dir);
            let qs: Vec<Question> = serde_json::from_str(&std::fs::read_to_string(questions)?)?;
            let enc = embed::Encoder::load(&model, embed::device(false)?, 512, true)?;
            let llm = ragcore::llm::Llm::new(&base, "llm").with_cache(std::path::Path::new("data/cache/p1.jsonl"))?;
            let run = Run { docs: &docs, qs: &qs, enc: &enc, llm: &llm, budget, conc, oracle };
            let rt = tokio::runtime::Runtime::new()?;
            let mut vecs = Default::default();
            let mut all = vec![];
            for (mn, m) in METHODS.iter().filter(|x| methods.is_empty() || methods.iter().any(|y| y == x.0)) {
                let (r, chunks) = rt.block_on(run.run(*m, n, &mut vecs))?;
                let v = |k: &'static str| ci(&r, move |o| o.verdict == k);
                let a = v("right");
                let pc = |x: f64| 100.0 * x;
                println!("{mn:13} right {:.1}% [{:.1}, {:.1}]  scale {:.1} period {:.1} other {:.1} abstain {:.1} | evidence {:.1} complete {:.1} | prompt tokens {:.0}", pc(a.0), pc(a.1), pc(a.2), pc(v("wrong-scale").0), pc(v("wrong-period").0), pc(v("other").0), pc(v("abstain").0), pc(ci(&r, |o| o.hit).0), pc(ci(&r, |o| o.complete).0), r.iter().map(|o| o.ctx_tokens as f64).sum::<f64>() / r.len() as f64);
                all.push(serde_json::json!({"method": mn, "n": n, "budget": budget, "oracle": oracle, "chunks": chunks, "outcomes": r}));
                save(&out, &all)?;
            }
        }
        C::Speed { dir, threads } => {
            if threads > 0 {
                rayon::ThreadPoolBuilder::new().num_threads(threads).build_global()?;
            }
            let f = files(&dir);
            let t = std::time::Instant::now();
            let (b, c) = f
                .par_iter()
                .map(|p| {
                    let h = std::fs::read_to_string(p).unwrap();
                    let d = parse(&h);
                    (h.len(), chunk(&d, Method::Bound(Bind::ALL), 512).len())
                })
                .reduce(|| (0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
            let s = t.elapsed().as_secs_f64();
            println!(
                "{}",
                serde_json::json!({"pipeline":"rust bound","threads":rayon::current_num_threads(),"filings":f.len(),"mb":b as f64 / 1e6,"chunks":c,"seconds":s,"mb_per_s":b as f64 / 1e6 / s,"peak_rss_mb":ragcore::mem::peak_rss_mb()})
            );
        }
        C::Intact { dir, n, out } => {
            let docs: Vec<(String, Doc)> =
                files(&dir).par_iter().map(|p| (name(p), parse(&std::fs::read_to_string(p).unwrap()))).collect();
            let mut res = vec![];
            for n in n {
                for (mn, m) in METHODS {
                    let per: Vec<serde_json::Value> = docs.par_iter().map(|(t, d)| { let cs = chunk(d, m, n); let mut ix: Vec<(usize, usize, usize)> = cs.iter().enumerate().flat_map(|(i, c)| c.cover.iter().map(move |s| (s.0, s.1, i))).collect(); ix.sort();
                    let w = ix.iter().map(|x| x.1 - x.0).max().unwrap_or(0); let mut s = [0usize; 8];
                    for f in &d.facts { let Some(nd) = needs(d, f) else { continue }; s[0] += 1; let mut best: Option<Intact> = None;
                        let hi = ix.partition_point(|x| x.0 <= f.span.0); for x in ix[..hi].iter().rev() { if x.0 + w < f.span.0 { break; } if x.1 >= f.span.1 { if let Some(i) = intact(&cs[x.2], f, &nd) { let sc = |i: &Intact| i.all() as u8 * 8 + i.label as u8 + i.period as u8 + i.unit as u8 + i.notes as u8; if best.as_ref().is_none_or(|b| sc(&i) > sc(b)) { best = Some(i); } } } }
                        if let Some(b) = best { s[1] += 1; s[2] += b.label as usize; s[3] += b.period as usize; s[4] += b.unit as usize; s[5] += b.notes as usize; s[6] += b.all() as usize; } if !nd.notes.is_empty() { s[7] += 1; } }
                    let tk: usize = cs.iter().map(|c| c.tokens).sum(); serde_json::json!({"filing": t, "facts": s[0], "found": s[1], "label": s[2], "period": s[3], "unit": s[4], "notes": s[5], "all": s[6], "chunks": cs.len(), "tokens": tk}) }).collect();
                    let sum = |k: &str| per.iter().map(|x| x[k].as_u64().unwrap()).sum::<u64>() as f64;
                    let f = sum("facts");
                    println!("{n:5} {mn:13} found {:5.1} label {:5.1} period {:5.1} unit {:5.1} notes {:5.1} ALL {:5.1}  chunks {} mean-tok {:.0} total-tok {:.2}M", 100.0 * sum("found") / f, 100.0 * sum("label") / f, 100.0 * sum("period") / f, 100.0 * sum("unit") / f, 100.0 * sum("notes") / f, 100.0 * sum("all") / f, sum("chunks"), sum("tokens") / sum("chunks"), sum("tokens") / 1e6);
                    res.push(serde_json::json!({"n": n, "method": mn, "filings": per}));
                }
            }
            std::fs::write(out, serde_json::to_string(&res)?)?;
        }
    }
    Ok(())
}
