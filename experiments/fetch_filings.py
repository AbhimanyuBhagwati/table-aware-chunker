"""Build the 10-K sample from a public Hugging Face mirror of raw EDGAR submissions.

Sampling rule (fixed before any experiment): a hand-written, sector-balanced list of
issuers; for each, the most recent filing in the mirror whose primary document is inline XBRL.
The issuer name is checked against the SEC submission header, not trusted from the list.
"""
import json, re, urllib.request, pathlib, sys
from concurrent.futures import ThreadPoolExecutor
REPO = "juand-r/ai-sec-10k-filings-since-2020"
OUT = pathlib.Path(__file__).resolve().parents[1] / "data/sec"; OUT.mkdir(parents=True, exist_ok=True)
CIKS = dict(AAPL=320193, MSFT=789019, NVDA=1045810, INTC=50863, CSCO=858877, ORCL=1341439, IBM=51143,
 JPM=19617, BAC=70858, GS=886982, AXP=4962, PGR=80661, JNJ=200406, PFE=78003, UNH=731766, MRK=310158, ABT=1800,
 WMT=104169, COST=909832, TGT=27419, HD=354950, NKE=320187, KO=21344, PEP=77476, PG=80424, CL=21665, GIS=40704,
 XOM=34088, CVX=93410, COP=1163165, SLB=87347, EOG=821189, CAT=18230, DE=315189, BA=12927, GE=40545, UPS=1090727, HON=773840, MMM=66740, LMT=936468,
 VZ=732712, T=732717, DIS=1744489, NFLX=1065280, CMCSA=1166691, NEE=753308, DUK=1326160, SO=92122, LIN=1707925, NEM=1164727,
 AMT=1053507, PLD=1045609, SPG=1063761, F=37996, GM=1467858, TSLA=1318605)
tree = json.load(urllib.request.urlopen(f"https://huggingface.co/api/datasets/{REPO}", timeout=120))["siblings"]
by = {}
for s in tree:
    p = s["rfilename"].split("/")
    if len(p) >= 5 and p[2] == "10-K": by.setdefault(int(p[1]), set()).add(s["rfilename"])
def order(path):
    a = path.split("/")[3]; yy = int(a.split("-")[1]); return (yy, a)
def one(kv):
    t, cik = kv
    for path in sorted(by.get(cik, []), key=order, reverse=True)[:2]:
        raw = urllib.request.urlopen(f"https://huggingface.co/datasets/{REPO}/resolve/main/{path}", timeout=300).read().decode("utf8", "replace")
        name = re.search(r"COMPANY CONFORMED NAME:\s*(.+)", raw); sic = re.search(r"STANDARD INDUSTRIAL CLASSIFICATION:\s*(.+)", raw)
        per = re.search(r"CONFORMED PERIOD OF REPORT:\s*(\d+)", raw); typ = re.search(r"CONFORMED SUBMISSION TYPE:\s*(\S+)", raw)
        for m in re.finditer(r"<DOCUMENT>\s*<TYPE>(\S+).*?<TEXT>(.*?)</TEXT>", raw, re.S):
            if m[1] == "10-K" and "<ix:nonFraction" in m[2]:
                html = re.sub(r"^\s*<XBRL>|</XBRL>\s*$", "", m[2])
                (OUT / f"{t}.htm").write_text(html)
                return dict(ticker=t, cik=cik, name=name[1].strip(), sic=(sic[1].strip() if sic else ""), period=per[1], form=typ[1],
                            accession=path.split("/")[3], source=path, bytes=len(html.encode()), facts=html.count("<ix:nonFraction"))
    return dict(ticker=t, missing=True, candidates=len(by.get(cik, [])))
with ThreadPoolExecutor(6) as ex: rows = list(ex.map(one, CIKS.items()))
ok = [r for r in rows if not r.get("missing")]
(OUT / "manifest.json").write_text(json.dumps(ok, indent=1))
for r in ok: print(r["ticker"], r["name"], r["period"], r["form"], round(r["bytes"]/1e6, 2), r["facts"])
print("missing:", [r["ticker"] for r in rows if r.get("missing")])
print(len(ok), "filings", round(sum(r["bytes"] for r in ok)/1e6), "MB", sum(r["facts"] for r in ok), "facts")
