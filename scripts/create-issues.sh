#!/usr/bin/env bash
# Creates the GitHub issues described in docs/wave-issues.md. Safe to run more than once:
# labels are created or updated, and an issue whose exact title already exists is skipped.
#
# Usage: scripts/create-issues.sh [owner/repo]   (default: the repo of the current checkout)
# Needs: gh (authenticated with `gh auth login`), awk.
set -euo pipefail

cd "$(dirname "$0")/.."
repo="${1:-$(gh repo view --json nameWithOwner -q .nameWithOwner)}"
file="docs/wave-issues.md"

label() { gh label create "$1" --repo "$repo" --color "$2" --description "$3" --force >/dev/null; }
label "Stellar Wave" "0e8a16" "Issue offered in the Stellar Wave on Drips"
label "complexity: trivial" "c5def5" "Wave complexity: trivial (100 points)"
label "complexity: medium" "fbca04" "Wave complexity: medium (150 points)"
label "complexity: high" "d93f0b" "Wave complexity: high (200 points)"
for t in feature test docs ci; do label "type: $t" "5319e7" "Type: $t"; done

existing="$(gh issue list --repo "$repo" --state all --limit 500 --json title -q '.[].title')"

# Split the file into one block per "## " heading.
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
awk -v dir="$tmp" '/^## /{n++; f=sprintf("%s/%03d", dir, n)} n>0{print > f}' "$file"

for block in "$tmp"/*; do
  title="$(head -n1 "$block" | sed 's/^## //')"
  if grep -Fxq "$title" <<<"$existing"; then
    echo "skip: $title"
    continue
  fi
  complexity="$(sed -n 's/^- Complexity: //p' "$block")"
  type="$(sed -n 's/^- Type: //p' "$block")"
  files="$(sed -n 's/^- Files: //p' "$block")"
  body="$(tail -n +2 "$block" | sed '/^- Complexity: /d;/^- Type: /d;/^- Files: /d')"
  body="$body

**Tech stack:** Rust, soroban-sdk 30 (testutils), Havoc
**Files:** $files

Run before opening the PR: \`cargo fmt --all --check\`, \`cargo clippy --all-targets --locked -- -D warnings\`, \`cargo test --all-targets --locked\`."
  gh issue create --repo "$repo" --title "$title" --body "$body" \
    --label "Stellar Wave" --label "complexity: $complexity" --label "type: $type" >/dev/null
  echo "created: $title"
done
