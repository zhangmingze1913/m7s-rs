#!/usr/bin/env bash
# A/B microbenchmark for the /api/streams serializer (v1.33 baseline vs candidate).
# Runs each prebuilt stream_json_bench example in counterbalanced A-B-B-A order.
set -u
OUT=/root/api_ab_micro.txt
: > "$OUT"
A=${AB_BENCH_A:-/root/m7s-ab/v1.33-stream_json_bench}
B=${AB_BENCH_B:-/root/m7s-target/release/examples/stream_json_bench}
for spec in A:1 B:1 B:2 A:2; do
  tag=${spec%%:*}
  idx=${spec##*:}
  if [ "$tag" = "A" ]; then bin=$A; else bin=$B; fi
  echo "=== ${tag}${idx} $bin ===" >> "$OUT"
  "$bin" 8000 >> "$OUT"
done
cat "$OUT"
