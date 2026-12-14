from lib import *
P = Paper("1-chunking"); I = P.load("intact.json"); Q = P.load("qa_summary.json"); S = P.load("speed.jsonl"); A = P.load("audit.json"); U = P.load("units.json"); O, E = Q["oracle"], Q["e2e"]; qs = P.load("questions.json")
NM = {"fixed": "Fixed size", "recursive": "Recursive", "table-rows": "Whole rows", "bound": "Bound", "bound+inline": "Bound + unit on rows", "bound-title": "Bound, no title", "bound-unit": "Bound, no unit", "bound-header": "Bound, no header repeat", "bound-notes": "Bound, no notes"}
def agg(n, m, k): return sum(f[k] for f in next(x for x in I if x["n"] == n and x["method"] == m)["filings"])
def keep(n, m, k="all"): return 100 * agg(n, m, k) / agg(n, m, "facts")
MAIN = ["fixed", "recursive", "table-rows", "bound"]
# context kept, by chunk size
fig, ax = plt.subplots(figsize=(4.6, 2.5)); C = dict(zip(MAIN, [GREY := "#8d96a3", ORANGE, AQUA, BLUE]))
for m in MAIN: y = [keep(n, m) for n in (256, 512, 1024)]; ax.plot([0, 1, 2], y, "-o", color=C[m], ms=5, mec="white", lw=2.4 if m == "bound" else 1.6); 
ends = sorted((keep(1024, m), m) for m in MAIN); pos = []
for y, m in ends: y = max(y, pos[-1] + 8) if pos else y; pos.append(y); ax.text(2.08, y, NM[m], va="center", fontsize=8.5)
ax.set_xticks([0, 1, 2], ["256", "512", "1,024"]); ax.set_xlim(-.1, 2.75); ax.set_ylim(0, 105); ax.set_yticks([0, 25, 50, 75, 100], ["0%", "25%", "50%", "75%", "100%"]); ax.set_xlabel("Chunk size (tokens)"); ax.set_title("Table facts that keep label, period, unit and footnotes"); P.save(fig, "kept")
# verdicts, oracle
ORD = [m for m in ["fixed", "recursive", "table-rows", "bound", "bound+inline", "bound-title", "bound-header", "bound-notes", "bound-unit"] if m in O]; fig, ax = plt.subplots(figsize=(7.1, 3.0)); left = [0] * len(ORD); y = list(range(len(ORD)))[::-1]
for k, n, c, t in (("right", "Right", BLUE, "white"), ("scale", "Right digits, wrong scale", ORANGE, "white"), ("period", "Wrong period", YELLOW, INK), ("other", "Wrong number", "#b9c0ca", INK), ("abstain", "No answer", "#e3e6ea", INK)):
    v = [O[m][k][0] for m in ORD]; ax.barh(y, v, .68, left=left, color=c, edgecolor="white", lw=1.2, label=n)
    for a, b, l in zip(y, v, left):
        if b > 6: ax.text(l + b / 2, a, f"{b:.0f}", ha="center", va="center", color=t, fontsize=8)
    left = [a + b for a, b in zip(left, v)]
ax.set_yticks(y, [NM[m] for m in ORD], color=INK); ax.set_xlim(0, 100); ax.set_xticks([0, 25, 50, 75, 100], ["0%", "25%", "50%", "75%", "100%"]); ax.grid(False); ax.spines["left"].set_visible(False); ax.legend(loc="lower center", ncol=5, bbox_to_anchor=(.42, -.3), handlelength=1, columnspacing=1.2); P.save(fig, "oracle")
# tables
def ci(v): return f"{v[0]:.1f} [{v[1]:.1f}, {v[2]:.1f}]"
def dl(v): return f"{v[0]:+.1f} [{v[1]:+.1f}, {v[2]:+.1f}]".replace("-", "$-$")
P.table("kept", [f"{NM[m]} & {agg(512, m, 'chunks'):,} & " + " & ".join(f"{keep(512, m, k):.1f}" for k in ("label", "period", "unit", "notes", "all")) for m in MAIN + ["bound-title", "bound-header", "bound-notes", "bound-unit"]], "lrrrrrr", "& Chunks & Label & Period & Unit & Notes & All")
for c, D in (("oracle", O), ("e2e", E)):
    T = [m for m in ORD if m in D]; P.table("qa_" + c, [f"{NM[m]} & {D[m]['evidence'][0]:.0f} & {ci(D[m]['right'])} & {ci(D[m]['read'])} & " + (dl(D[m]["vs_recursive"]["right"]) if "vs_recursive" in D[m] else "--") for m in T], "lrrrr", "& Evidence & Right & Right digits & Right, minus recursive")
r1 = min((x for x in S if x["pipeline"].startswith("rust") and x["threads"] == 1), key=lambda x: x["seconds"]); rn = min((x for x in S if x["pipeline"].startswith("rust") and x["threads"] == 14), key=lambda x: x["seconds"]); p1, pn = [next(x for x in S if x["pipeline"].startswith("python") and x["threads"] == t) for t in (1, 14)]; f1 = lambda v: f"{v:.1f}"; pc = lambda v: f"{v:.1f}%"
P.num(filings=r1["filings"], mb=f"{r1['mb']:.0f}", nq=len(qs), nqNote=sum(q["has_note"] for q in qs), nqSeg=sum(q["dims"] > 0 for q in qs), nqPrior=sum(q["prior"] for q in qs), kFixed=pc(keep(512, "fixed")), kRec=pc(keep(512, "recursive")), kRows=pc(keep(512, "table-rows")), kBound=pc(keep(512, "bound")), kFixedS=pc(keep(256, "fixed")), kBoundS=pc(keep(256, "bound")), cRec=f"{agg(512, 'recursive', 'chunks'):,}", cBound=f"{agg(512, 'bound', 'chunks'):,}", cRatio=f1(agg(512, "bound", "chunks") / agg(512, "recursive", "chunks")), tExtra=f"{100 * (agg(512, 'bound', 'tokens') / agg(512, 'recursive', 'tokens') - 1):.0f}%",
    oFixed=pc(O["fixed"]["right"][0]), oRec=pc(O["recursive"]["right"][0]), oRows=pc(O["table-rows"]["right"][0]), oBound=pc(O["bound"]["right"][0]), oUnit=pc(O["bound-unit"]["right"][0]), oHead=pc(O["bound-header"]["right"][0]), oTitle=pc(O["bound-title"]["right"][0]), oNotes=pc(O["bound-notes"]["right"][0]), dBR=dl(O["bound"]["vs_recursive"]["right"]), dBRead=dl(O["bound"]["vs_recursive"]["read"]), dUB=dl(O["bound-unit"]["vs_bound"]["right"]), dHB=dl(O["bound-header"]["vs_bound"]["right"]), dNB=dl(O["bound-notes"]["vs_bound"]["right"]), dTB=dl(O["bound-title"]["vs_bound"]["right"]), rdRec=pc(O["recursive"]["read"][0]), rdBound=pc(O["bound"]["read"][0]), scBound=pc(O["bound"]["scale"][0]), scUnit=pc(O["bound-unit"]["scale"][0]), tokB=f"{O['bound']['tokens']:.0f}", tokR=f"{O['recursive']['tokens']:.0f}",
    uRight=pc(100 * U["written_right"] / U["written"]), uCover=pc(100 * U["written"] / U["scaled_money_facts"]), uBad=f"{U['other_written_wrong']:,}", uOther=f"{U['other_facts']:,}", uMoney=f"{U['scaled_money_facts']:,}",
    rsOne=f1(r1["seconds"]), rsN=f"{rn['seconds']:.2f}", rsMem=f"{r1['peak_rss_mb']:.0f}", rsMemN=f"{rn['peak_rss_mb']:.0f}", pyOne=f1(p1["seconds"]), pyN=f1(pn["seconds"]), pyMem=f"{p1['peak_rss_mb']:.0f}", spOne=f"{p1['seconds'] / r1['seconds']:.0f}", spN=f"{pn['seconds'] / rn['seconds']:.0f}", mbs=f"{r1['mb_per_s']:.0f}", mbsN=f"{rn['mb_per_s']:,.0f}")
if "bound+inline" in O: P.num(oInl=pc(O["bound+inline"]["right"][0]), dInl=dl(O["bound+inline"]["vs_bound"]["right"]), dInlR=dl(O["bound+inline"]["vs_recursive"]["right"]), scInl=pc(O["bound+inline"]["scale"][0]))
if "bound" in E: P.num(eRec=pc(E["recursive"]["right"][0]), eBound=pc(E["bound"]["right"][0]), eFixed=pc(E["fixed"]["right"][0]), eRows=pc(E["table-rows"]["right"][0]), evRec=pc(E["recursive"]["evidence"][0]), evBound=pc(E["bound"]["evidence"][0]), dE=dl(E["bound"]["vs_recursive"]["right"]), abRec=pc(E["recursive"]["abstain"][0]), abBound=pc(E["bound"]["abstain"][0]))
if "bound+inline" in E: P.num(eInl=pc(E["bound+inline"]["right"][0]), dEInl=dl(E["bound+inline"]["vs_recursive"]["right"]), evInl=pc(E["bound+inline"]["evidence"][0]))
P.num(auLab=pc(A["label"]), auHead=pc(A["header"]), auUnit=pc(A["unit"]), auYr=pc(A["years_right"]), auYrN=f"{A['years_checked']:,}", nTab=f"{A['in_tables']:,}")
# --- fresh questions and the larger model
for k, v in {"F": "fresh_oracle", "G": "fresh_e2e", "H": "oracle_30b"}.items():
    D = Q.get(v) or {}
    if "bound+inline" not in D: continue
    P.num(**{f"rec{k}": pc(D["recursive"]["right"][0]), f"bnd{k}": pc(D["bound"]["right"][0]), f"inl{k}": pc(D["bound+inline"]["right"][0]), f"dir{k}": dl(D["bound+inline"]["vs_recursive"]["right"]), f"dib{k}": dl(D["bound+inline"]["vs_bound"]["right"]), f"dbr{k}": dl(D["bound"]["vs_recursive"]["right"]), f"scr{k}": pc(D["recursive"]["scale"][0]), f"scb{k}": pc(D["bound"]["scale"][0]), f"sci{k}": pc(D["bound+inline"]["scale"][0])})
    if "bound-unit" in D: P.num(**{f"unt{k}": pc(D["bound-unit"]["right"][0]), f"dub{k}": dl(D["bound-unit"]["vs_bound"]["right"])})
rows = []
for c, t in (("oracle", "Given chunk"), ("e2e", "End to end")):
    for k, n in ((c, "First"), ("fresh_" + c, "Fresh"), ("both_" + c, "Both")): D = Q[k]; rows.append(f"{t} & {n}" + "".join(f" & {D[m]['right'][0]:.1f}" for m in ("recursive", "bound", "bound+inline")) + f" & {dl(D['bound']['vs_recursive']['right'])} & {dl(D['bound+inline']['vs_recursive']['right'])}"); t = ""
    if c == "oracle": rows.append("\\midrule")
P.table("fresh", rows, "llrrrrr", "Condition & Questions & Recursive & Bound & + unit & Bound, difference & + unit, difference")
BO, BE = Q["both_oracle"], Q["both_e2e"]; P.num(pRec=pc(BO["recursive"]["right"][0]), pBnd=pc(BO["bound"]["right"][0]), pInl=pc(BO["bound+inline"]["right"][0]), pdInl=dl(BO["bound+inline"]["vs_recursive"]["right"]), pdBnd=dl(BO["bound"]["vs_recursive"]["right"]), peRec=pc(BE["recursive"]["right"][0]), peInl=pc(BE["bound+inline"]["right"][0]), pedInl=dl(BE["bound+inline"]["vs_recursive"]["right"]), pedBnd=dl(BE["bound"]["vs_recursive"]["right"]), pevRec=pc(BE["recursive"]["evidence"][0]), pevBnd=pc(BE["bound"]["evidence"][0]), prdRec=pc(BO["recursive"]["read"][0]), prdBnd=pc(BO["bound"]["read"][0]), prdD=dl(BO["bound"]["vs_recursive"]["read"]), nBoth=len(qs) + len(P.load("questions_fresh.json")))
if "bound+inline" in (Q.get("oracle_30b") or {}): P.table("big", [f"{NM[m] if m != 'bound+inline' else 'Bound + unit on rows'} & " + " & ".join(f"{D[m]['right'][0]:.1f} & {D[m]['scale'][0]:.1f} & " + (dl(D[m]["vs_recursive"]["right"]) if "vs_recursive" in D[m] else "--") if m in D else "-- & -- & --" for D in (Q["fresh_oracle"], Q["oracle_30b"])) for m in ("recursive", "bound-unit", "bound", "bound+inline")], "lrrrrrr", "& \\multicolumn{3}{c}{4B model} & \\multicolumn{3}{c}{30B model}\\\\ & Right & Wrong scale & Difference & Right & Wrong scale & Difference")
if "bound+inline" in (Q.get("fresh_oracle") or {}): P.num(nFresh=len(P.load("questions_fresh.json")))
P.done()
