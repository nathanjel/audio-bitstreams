#!/usr/bin/env bash

repo_root_from_script() {
  local script_dir="$1"
  cd "$script_dir/.." && pwd
}

resolve_output_dir() {
  local provided="${1:-}"
  local prefix="$2"
  if [[ -n "$provided" ]]; then
    mkdir -p "$provided"
    printf '%s\n' "$provided"
    return 0
  fi
  mktemp -d "${TMPDIR:-/tmp}/${prefix}-XXXXXX"
}

log_msg() {
  local log_file="$1"
  shift
  echo "[$(date -u +%Y-%m-%dT%H:%M:%SZ)] $*" | tee -a "$log_file"
}

run_cmd() {
  local log_file="$1"
  shift
  {
    echo
    echo "+ $*"
    "$@"
  } >> "$log_file" 2>&1
}
