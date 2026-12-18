#!/usr/bin/env bash
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
attempts=5

for attempt in $(seq "$attempts"); do
  if "$here/gradlew" -p "$here" :app:connectedDebugAndroidTest --dry-run "$@"; then
    exit 0
  fi
  if [ "$attempt" -lt "$attempts" ]; then
    echo "attempt $attempt of $attempts could not resolve the test runner, asking again"
    sleep $((attempt * 30))
  fi
done
exit 1
