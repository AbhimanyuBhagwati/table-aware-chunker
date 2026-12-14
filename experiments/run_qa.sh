#!/bin/bash
# Both QA conditions for project 1. Replies are cached in data/cache, so a rerun resumes.
cd "$(dirname "$0")/.." || exit 1
R=results; C=(target/release/chunker qa data/sec --questions $R/questions.json --model models/bge-small-en-v1.5)
"${C[@]}" --oracle --out $R/qa_oracle.json | tee $R/qa_oracle.txt
"${C[@]}" --methods fixed,recursive,table-rows,bound --out $R/qa_e2e.json | tee $R/qa_e2e.txt
