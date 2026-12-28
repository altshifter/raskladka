#!/bin/sh
# Run a command in the development container: sh docker/dev.sh cargo test
set -e
root=$(cd "$(dirname "$0")/.." && (pwd -W 2>/dev/null || pwd))
export MSYS_NO_PATHCONV=1
exec docker run --rm -i ${DEV_ARGS:-} -v "$root:/src" -v raskladka-target:/target \
  -e CARGO_TARGET_DIR=/target -w /src raskladka-dev "$@"
