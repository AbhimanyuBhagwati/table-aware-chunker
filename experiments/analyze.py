"""Paired comparisons for project 1. Filings are resampled as whole units because questions from one filing are alike."""
import json, numpy as np, pathlib
R = pathlib.Path("results"); rng = np.random.default_rng(0); out = {}
def load(f): p = R / f; return {d["method"]: {o["id"]: o for o in d["outcomes"]} for d in json.loads(p.read_text())} if p.exists() else {}
def boot(v, g, n=10000):
    fs = sorted(set(g)); s = np.array([sum(a for a, b in zip(v, g) if b == f) for f in fs], float); c = np.array([g.count(f) for f in fs], float); i = rng.integers(0, len(fs), (n, len(fs))); m = s[i].sum(1) / c[i].sum(1)
    return [100 * float(np.mean(v)), *(100 * np.percentile(m, [2.5, 97.5])).tolist()]
K = {"right": lambda o: o["verdict"] == "right", "read": lambda o: o["verdict"] in ("right", "wrong-scale"), "scale": lambda o: o["verdict"] == "wrong-scale", "period": lambda o: o["verdict"] == "wrong-period", "other": lambda o: o["verdict"] == "other", "abstain": lambda o: o["verdict"] == "abstain", "evidence": lambda o: o["hit"], "complete": lambda o: o["complete"]}
# the last three use the fresh question set, which no design decision has seen
for cond, files in {"oracle": ["qa_oracle", "qa_oracle_inline"], "e2e": ["qa_e2e", "qa_e2e_inline"], "fresh_oracle": ["fresh_oracle"], "fresh_e2e": ["fresh_e2e"], "oracle_30b": ["qa_oracle_30b"], "both_oracle": ["qa_oracle", "qa_oracle_inline", "+fresh_oracle"], "both_e2e": ["qa_e2e", "qa_e2e_inline", "+fresh_e2e"]}.items():
    M = {}; [M.update(load(f"{f}.json")) for f in files if f[0] != "+"]; out[cond] = {}
    for f in files:  # "+" pools a second question set: keep the methods both sets have, and number its questions after the first
        if f[0] == "+": N = load(f"{f[1:]}.json"); M = {m: M[m] | {10000 + i: o for i, o in N[m].items()} for m in M if m in N}
    for m, d in M.items():
        ids = sorted(d); g = [d[i]["filing"] for i in ids]; r = {k: boot([f(d[i]) for i in ids], g) for k, f in K.items()}; r["tokens"] = float(np.mean([d[i]["ctx_tokens"] for i in ids]))
        for b in ("recursive", "bound"):
            if b in M and m != b: r[f"vs_{b}"] = {k: boot([float(K[k](d[i])) - float(K[k](M[b][i])) for i in ids], g) for k in ("right", "read", "scale")}
        out[cond][m] = r; print(cond, f"{m:13}", " ".join(f"{k} {v[0]:.1f}" for k, v in r.items() if isinstance(v, list)), "| right vs recursive", [round(x, 1) for x in r.get("vs_recursive", {}).get("right", [])], "| vs bound", [round(x, 1) for x in r.get("vs_bound", {}).get("right", [])])
(R / "qa_summary.json").write_text(json.dumps(out, indent=1))
