"""A typical Python pipeline on the same filings: BeautifulSoup (lxml backend) text, then LangChain's recursive splitter.
It does strictly less work than the Rust chunker: no table, unit, header or footnote recovery."""
import glob, json, resource, sys, time
from concurrent.futures import ProcessPoolExecutor
from bs4 import BeautifulSoup
from langchain_text_splitters import RecursiveCharacterTextSplitter
def one(p):
    h = open(p).read(); t = BeautifulSoup(h, "lxml").get_text("\n", strip=True)
    return len(h.encode()), len(RecursiveCharacterTextSplitter(chunk_size=2000, chunk_overlap=250).split_text(t))
if __name__ == "__main__":
    w = int(sys.argv[1]); f = sorted(glob.glob("data/sec/*.htm")); t = time.time()
    r = list(map(one, f)) if w == 1 else list(ProcessPoolExecutor(w).map(one, f)); s = time.time() - t
    ru = resource.getrusage(resource.RUSAGE_SELF if w == 1 else resource.RUSAGE_CHILDREN).ru_maxrss / 1e6
    mb = sum(x[0] for x in r) / 1e6
    print(json.dumps(dict(pipeline="python bs4+langchain", threads=w, filings=len(f), mb=mb, chunks=sum(x[1] for x in r), seconds=s, mb_per_s=mb / s, peak_rss_mb=ru, rss_note="largest single process")))
