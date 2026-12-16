#!/usr/bin/env bash
set -u
cd /mnt/c/Users/Administrator/Documents/deepseek-harness/default-workspace/m7s-rs
for w in 1 0; do
  echo "===== workers=$w (1=single worker, 0=auto) ====="
  export M7S_DISPATCHER_WORKERS="$w"
  bash tools/fullchain_kiri.sh
  bash tools/concurrency_kiri.sh
done
unset M7S_DISPATCHER_WORKERS
