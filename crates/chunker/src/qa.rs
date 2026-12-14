//! End-to-end question answering over the filings. Questions and answers come from the filers' own
//! XBRL tags, so no language model ever writes or grades an answer key.
use crate::{chunk::*, parse::*};
use anyhow::Result;
use ragcore::{
    bm25::{rank, rrf, Bm25},
    llm::{Llm, Opts},
    stats::cluster_bootstrap,
};
use rand::{seq::SliceRandom, SeedableRng};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Question {
    pub id: usize,
    pub filing: String,
    pub company: String,
    pub question: String,
    pub value: f64,
    pub scale: i32,
    pub concept: String,
    pub ctx: String,
    pub period: String,
    pub has_note: bool,
    pub dims: usize,
    pub prior: bool,
    /// Same concept and segment in other periods: matching one of these is a wrong-period error.
    pub others: Vec<f64>,
}

fn words(s: &str) -> String {
    let s = s.rsplit(':').next().unwrap_or(s);
    let s = s.strip_suffix("Member").unwrap_or(s);
    let c: Vec<char> = s.chars().collect();
    let mut o = String::new();
    for i in 0..c.len() {
        if i > 0
            && c[i].is_uppercase()
            && (c[i - 1].is_lowercase() || (i + 1 < c.len() && c[i + 1].is_lowercase() && c[i - 1].is_uppercase()))
        {
            o.push(' ');
        }
        o.push(c[i]);
    }
    o
}
fn days(s: &str) -> i64 {
    let p: Vec<i64> = s.split('-').map(|x| x.parse().unwrap_or(1)).collect();
    let (y, m) = if p[1] <= 2 { (p[0] - 1, p[1] + 9) } else { (p[0], p[1] - 3) };
    365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + p[2]
}

pub fn questions(
    docs: &[(String, String, Doc)],
    per: usize,
    seed: u64,
    skip: &std::collections::HashSet<(String, String)>,
) -> Vec<Question> {
    let mut out: Vec<Question> = vec![];
    for (t, company, d) in docs {
        let mut by: FxHashMap<(String, String), Vec<(&Context, f64)>> = FxHashMap::default();
        let key = |f: &Fact, c: &Context| (f.name.clone(), format!("{:?}|{}", c.dims, c.start.is_some()));
        for f in &d.facts {
            if let (Some(c), Some(v)) = (d.ctx.get(&f.ctx), f.value()) {
                by.entry(key(f, c)).or_default().push((c, v));
            }
        }
        let last = d
            .facts
            .iter()
            .filter_map(|f| d.ctx.get(&f.ctx))
            .filter(|c| c.start.as_ref().is_some_and(|s| days(&c.end) - days(s) > 340))
            .map(|c| c.end.clone())
            .max()
            .unwrap_or_default();
        let mut cand: Vec<Question> = vec![];
        let mut seen = std::collections::HashSet::new();
        for f in &d.facts {
            let (Some(n), Some(c), Some(v)) = (needs(d, f), d.ctx.get(&f.ctx), f.value()) else { continue };
            // Annual or year-end money facts, in a table with a visible label and column header, with at least 3 digits.
            if !f.unit.eq_ignore_ascii_case("usd")
                || f.scale < 3
                || f.raw.chars().filter(|c| c.is_ascii_digit()).count() < 3
                || c.dims.len() > 1
                || n.label.is_empty()
                || n.period.is_empty()
            {
                continue;
            }
            if c.dims.iter().any(|x| !x.1.ends_with("Member")) || !f.name.starts_with("us-gaap:") {
                continue;
            }
            let when = match &c.start {
                Some(s) if (350..=380).contains(&(days(&c.end) - days(s))) => {
                    format!("for the fiscal year ended {}", c.end)
                }
                Some(_) => continue,
                None => format!("as of {}", c.end),
            };
            if !seen.insert((f.name.clone(), f.ctx.clone())) {
                continue;
            }
            let all = &by[&key(f, c)];
            if all
                .iter()
                .any(|x| x.0.end == c.end && x.0.start == c.start && (x.1.abs() - v.abs()).abs() > 0.02 * v.abs())
            {
                continue;
            } // filer reports two different values
            let seg = c.dims.first().map(|x| format!(" for {}", words(&x.1))).unwrap_or_default();
            cand.push(Question {
                id: 0,
                filing: t.clone(),
                company: company.clone(),
                question: format!("What was {company}'s \"{}\"{seg}, {when}?", words(&f.name)),
                value: v,
                scale: f.scale,
                concept: f.name.clone(),
                ctx: f.ctx.clone(),
                period: c.end.clone(),
                has_note: !n.notes.is_empty(),
                dims: c.dims.len(),
                prior: c.end != last,
                others: all.iter().filter(|x| x.0.end != c.end).map(|x| x.1).collect(),
            });
        }
        let mut r = rand_chacha::ChaCha8Rng::seed_from_u64(seed ^ d.text.len() as u64);
        cand.retain(|q| !skip.contains(&(q.filing.clone(), q.concept.clone())));
        cand.shuffle(&mut r);
        // One question per concept so a single table cannot dominate a filing.
        let mut used = std::collections::HashSet::new();
        let mut k = 0;
        for q in cand {
            if k < per && used.insert(q.concept.clone()) {
                out.push(q);
                k += 1;
            }
        }
    }
    for (i, q) in out.iter_mut().enumerate() {
        q.id = i;
    }
    out
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Outcome {
    pub id: usize,
    pub filing: String,
    pub verdict: String,
    pub hit: bool,
    pub complete: bool,
    pub answer: String,
    pub ctx_tokens: u64,
    pub rank: Option<usize>,
}
/// right, wrong-scale, wrong-period, abstain or other.
pub fn grade(q: &Question, reply: &str) -> (String, String) {
    #[derive(Deserialize)]
    struct R {
        found: bool,
        number: String,
        unit: String,
    }
    let Ok(r) = serde_json::from_str::<R>(reply) else { return ("other".into(), reply.chars().take(80).collect()) };
    let shown = format!("{} {}", r.number, r.unit);
    if !r.found {
        return ("abstain".into(), shown);
    }
    let Ok(x) = r
        .number
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect::<String>()
        .trim_matches('.')
        .parse::<f64>()
    else {
        return ("other".into(), shown);
    };
    let m = match r.unit.as_str() {
        "thousands" => 1e3,
        "millions" => 1e6,
        "billions" => 1e9,
        _ => 1.0,
    };
    let near = |a: f64, b: f64| b != 0.0 && (a.abs() / b.abs() - 1.0).abs() <= 0.005;
    let v = if near(x * m, q.value) {
        "right"
    } else if [1.0, 1e3, 1e6, 1e9].iter().any(|s| near(x * s, q.value)) {
        "wrong-scale"
    } else if q.others.iter().any(|o| [1.0, 1e3, 1e6, 1e9].iter().any(|s| near(x * s, *o))) {
        "wrong-period"
    } else {
        "other"
    };
    (v.into(), shown)
}
pub const SYS: &str = "You answer questions about a company's 10-K using only the excerpts given. Report the number exactly as printed, and report the unit that the excerpt states for it. If the excerpts do not state a unit, use \"as printed\". If the excerpts do not contain the number, set found to false.";
pub fn schema() -> serde_json::Value {
    serde_json::json!({"type":"object","properties":{"found":{"type":"boolean"},"number":{"type":"string","maxLength":24},"unit":{"type":"string","enum":["as printed","thousands","millions","billions"]}},"required":["found","number","unit"],"additionalProperties":false})
}

pub struct Run<'a> {
    pub docs: &'a [(String, String, Doc)],
    pub qs: &'a [Question],
    pub enc: &'a embed::Encoder,
    pub llm: &'a Llm,
    pub budget: usize,
    pub conc: usize,
    /// Skip retrieval errors: give the model the best-ranked chunk that contains the fact, and nothing else.
    pub oracle: bool,
}
impl Run<'_> {
    /// Retrieve inside the right filing (BM25 + dense, fused), fill a fixed token budget, ask, grade.
    pub async fn run(
        &self,
        m: Method,
        n: usize,
        vecs: &mut FxHashMap<String, Vec<f32>>,
    ) -> Result<(Vec<Outcome>, usize)> {
        let qv = self.enc.embed(
            &self
                .qs
                .iter()
                .map(|q| format!("Represent this sentence for searching relevant passages: {}", q.question))
                .collect::<Vec<_>>(),
            8192,
        )?;
        let (mut prompts, mut res, mut total) = (vec![], vec![], 0);
        for (t, _, d) in self.docs {
            let qs: Vec<&Question> = self.qs.iter().filter(|q| q.filing == *t).collect();
            if qs.is_empty() {
                continue;
            }
            let cs = chunk(d, m, n);
            total += cs.len();
            let mut new: Vec<&String> = cs.iter().map(|c| &c.text).filter(|x| !vecs.contains_key(*x)).collect();
            new.sort();
            new.dedup();
            let v = self.enc.embed(&new, 8192)?;
            for (i, x) in new.iter().enumerate() {
                vecs.insert((*x).clone(), v[i * self.enc.dim..(i + 1) * self.enc.dim].to_vec());
            }
            let bm = Bm25::build(&cs.iter().map(|c| c.text.as_str()).collect::<Vec<_>>());
            for q in qs {
                let dense: Vec<f32> = cs
                    .iter()
                    .map(|c| {
                        ragcore::simd::dot_f32(&qv[q.id * self.enc.dim..(q.id + 1) * self.enc.dim], &vecs[&c.text])
                    })
                    .collect();
                let order = rrf(&[rank(&bm.scores(&q.question)), rank(&dense)], cs.len());
                // Every place in the filing that states this fact counts as evidence.
                let ev: Vec<&Fact> = d.facts.iter().filter(|f| f.name == q.concept && f.ctx == q.ctx).collect();
                let (mut used, mut pick) = (0, vec![]);
                if self.oracle {
                    pick.extend(order.iter().copied().find(|i| ev.iter().any(|f| covers(&cs[*i], f.span))));
                } else {
                    for i in order {
                        if used + cs[i].tokens > self.budget {
                            if pick.is_empty() {
                                pick.push(i);
                            }
                            break;
                        }
                        used += cs[i].tokens;
                        pick.push(i);
                    }
                }
                let mut o = Outcome { id: q.id, filing: t.clone(), ..Default::default() };
                for (r, i) in pick.iter().enumerate() {
                    for f in &ev {
                        if covers(&cs[*i], f.span) {
                            o.hit = true;
                            o.rank.get_or_insert(r);
                            o.complete |= needs(d, f).is_none_or(|n| intact(&cs[*i], f, &n).is_some_and(|x| x.all()));
                        }
                    }
                }
                prompts.push((
                    SYS.to_string(),
                    format!(
                        "{}\n\nQuestion: {}",
                        pick.iter()
                            .enumerate()
                            .map(|(k, i)| format!("[Excerpt {}]\n{}", k + 1, cs[*i].text))
                            .collect::<Vec<_>>()
                            .join("\n\n"),
                        q.question
                    ),
                ));
                res.push(o);
            }
        }
        let rs = self
            .llm
            .many(&prompts, self.conc, &Opts { max_tokens: 60, schema: Some(schema()), ..Default::default() })
            .await?;
        for (o, r) in res.iter_mut().zip(rs) {
            let q = &self.qs[o.id];
            (o.verdict, o.answer) = grade(q, &r.text);
            o.ctx_tokens = r.prompt_tokens;
        }
        Ok((res, total))
    }
}
/// Mean and 95% interval, resampling whole filings.
pub fn ci(rs: &[Outcome], f: impl Fn(&Outcome) -> bool) -> (f64, f64, f64) {
    let mut g: std::collections::BTreeMap<&str, Vec<f64>> = Default::default();
    for r in rs {
        g.entry(&r.filing).or_default().push(f(r) as u8 as f64);
    }
    cluster_bootstrap(&g.into_values().collect::<Vec<_>>(), 4000, 7)
}
pub fn save<T: Serialize>(p: &Path, x: &T) -> Result<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    Ok(std::fs::write(p, serde_json::to_string_pretty(x)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grading() {
        let q = Question {
            id: 0,
            filing: "".into(),
            company: "".into(),
            question: "".into(),
            value: 307003e6,
            scale: 6,
            concept: "".into(),
            ctx: "".into(),
            period: "".into(),
            has_note: false,
            dims: 0,
            prior: false,
            others: vec![294866e6],
        };
        let g = |n: &str, u: &str| grade(&q, &format!(r#"{{"found":true,"number":"{n}","unit":"{u}"}}"#)).0;
        assert_eq!(g("$307,003", "millions"), "right");
        assert_eq!(g("307.0", "billions"), "right");
        assert_eq!(g("307,003", "as printed"), "wrong-scale");
        assert_eq!(g("294,866", "millions"), "wrong-period");
        assert_eq!(g("12", "millions"), "other");
        assert_eq!(words("us-gaap:IncomeTaxesPaidNet"), "Income Taxes Paid Net");
        assert_eq!(days("2025-03-01") - days("2024-03-01"), 365);
    }
}
