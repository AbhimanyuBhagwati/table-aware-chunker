# Table-aware chunker

**Cut annual reports into pieces for AI search without separating a number from its year, unit or footnote.** Written in Rust, tested on 55 real company reports.

[![One number needs its neighbors: row name, year, unit, footnote](films/poster.jpg)](films/1a-tables-that-keep-their-meaning.mp4)

A table says `109,158`. The unit, "dollars in millions", stands 20 rows higher. Cut the table in the middle, and an AI can no longer tell 109 thousand from 109 billion.

## Results

| | Common splitter | This chunker |
|---|---|---|
| Table numbers that keep all their context (512 tokens) | 61% | **99.9%** |
| Fully right answers, 4B model, right piece given | 21% | **30%** (+9.0 points, 95% interval 4.6 to 13.5) |
| Fully right answers, 30B model, right piece given | 37% | **52%** |
| Fully right answers when search must find the piece, 4B model | 18% | 21% (not conclusive: −1.2 to +7.3) |
| Parse and cut 284 MB, one core | Python: 19.8 s | **Rust: 1.6 s** |

![Share of table facts that keep label, period, unit and footnotes](paper/figs/kept.png)

The answer key does not come from a person or an AI. Companies must tag the numbers in these reports with their exact value, period and scale. The tests use those hidden tags.

## How it works

```mermaid
flowchart LR
  H[Report as HTML] --> P[One-pass parser]
  P --> T[One text buffer plus byte spans]
  T --> S[Find header rows, unit line, footnote marks]
  S --> B[Pack rows, each piece carries title, unit, header, cited notes]
  B --> V[Keyword + vector search]
  V --> M[Local language model]
  X[Numbers the company tagged itself] --> K[Answer key]
  K --> G[Grade: right, wrong scale, wrong period, wrong number, no answer]
  M --> G
```

| File | Contents |
|---|---|
| [`parse.rs`](crates/chunker/src/parse.rs) | Reads the report in one pass and finds tables, headers, units and notes |
| [`chunk.rs`](crates/chunker/src/chunk.rs) | Every chunker, including the simple ones used for comparison |
| [`qa.rs`](crates/chunker/src/qa.rs) | Builds the questions and grades the answers |

## Quick start

You need an Apple Silicon Mac, [Rust](https://rustup.rs) 1.88 or newer, and Python 3. `setup.sh` downloads the reports and a small embedding model (about 400 MB).

```bash
./setup.sh
```
```bash
cargo build --release
```
```bash
target/release/chunker intact data/sec --out intact.json
```

The last command prints, for each chunker and size, how many of the 135,821 tagged table numbers keep their label, period, unit and notes. No language model is needed. To see how the parser understands a table:

```bash
target/release/chunker inspect data/sec/AAPL.htm
```

<details><summary><b>Run the question-and-answer experiment</b></summary>

```bash
./serve.sh
```
This starts the language model with [vLLM](https://github.com/vllm-project/vllm) on port 8100. On a Mac it needs the [vllm-metal](https://github.com/vllm-project/vllm-metal) plugin. Keep it running and use a second terminal.

```bash
experiments/run_qa.sh
```

Results go to `results/`. `experiments/analyze.py` computes the intervals, and `paper/build.sh` rebuilds the paper from the result files.
</details>

## Good to know

- Use the `bound+inline` method. It also writes the unit on every row. For the small model, that was what helped.
- It makes about 1.8 times as many pieces, so the search index grows.
- It reads the HTML of SEC filings only, not PDF files.

## Learn more

- **Paper:** [paper/paper.pdf](paper/paper.pdf)
- **Short films** (3 minutes each): [the idea](films/1a-tables-that-keep-their-meaning.mp4), [how it was built](films/1b-how-the-table-chunker-was-built.mp4)
- **Lessons:** [6. Chunking 1: the design](https://github.com/AbhimanyuBhagwati/rag-in-rust-course/releases/download/v1.0/06-chunking-the-design.mp4) · [7. Chunking 2: the proof](https://github.com/AbhimanyuBhagwati/rag-in-rust-course/releases/download/v1.0/07-chunking-the-proof.mp4) · [16. Inside the parser](https://github.com/AbhimanyuBhagwati/rag-in-rust-course/releases/download/v1.0/16-inside-the-parser.mp4) · [17. How a program reads a table](https://github.com/AbhimanyuBhagwati/rag-in-rust-course/releases/download/v1.0/17-how-a-program-reads-a-table.mp4) · [18. Filling a chunk](https://github.com/AbhimanyuBhagwati/rag-in-rust-course/releases/download/v1.0/18-filling-a-chunk.mp4) · [19. Questions and grades without a judge](https://github.com/AbhimanyuBhagwati/rag-in-rust-course/releases/download/v1.0/19-questions-and-grades-without-a-judge.mp4)

## The whole series

| Repository | What it is |
|---|---|
| [table-aware-chunker](https://github.com/AbhimanyuBhagwati/table-aware-chunker) | Cut documents without separating a number from its meaning |
| [insurance-clause-search](https://github.com/AbhimanyuBhagwati/insurance-clause-search) | Find the right clause from everyday words |
| [permission-aware-vector-search](https://github.com/AbhimanyuBhagwati/permission-aware-vector-search) | Search a million documents, return only what the user may read |
| [resume-ranker-audit](https://github.com/AbhimanyuBhagwati/resume-ranker-audit) | Does a ranker judge fit, or only recognize resumes? |
| [rag-release-gate](https://github.com/AbhimanyuBhagwati/rag-release-gate) | Stop chatbot updates that make answers worse |
| [rust-next-to-python](https://github.com/AbhimanyuBhagwati/rust-next-to-python) | The same programs in both languages, measured |
| [rag-in-rust-course](https://github.com/AbhimanyuBhagwati/rag-in-rust-course) | 46 videos and a handbook that explain all of it |

## About this project

Built by Abhimanyu Bhagwati with an AI coding agent (Claude Code). The paper is not peer reviewed. All timings are from one laptop, an Apple M3 Max with 36 GB; yours will differ.

Code: [MIT](LICENSE). The reports are public SEC filings and are downloaded by the setup script from a [public mirror](https://huggingface.co/datasets/juand-r/ai-sec-10k-filings-since-2020).
