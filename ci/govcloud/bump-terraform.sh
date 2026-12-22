#!/usr/bin/env bash
# Opens or updates one rolling PR in terraform-coralogix-aws that moves the
# coralogix-aws-shipper module's govcloud_default_version to <version>.
# Called by publish-govcloud after the GovCloud upload and smoke tests pass.
#
#   GH_TOKEN=... ci/govcloud/bump-terraform.sh <version>
#
# Why: the GovCloud buckets are write-once, so there is no unversioned "latest" key and the
# module must pin a version. Without this, GovCloud Terraform users fall behind
# template-govcloud.yaml. Same approach as cloudwatch-metric-streams-lambda-transformation's
# ci/bump-consumers.sh:
#   - never downgrades: takes the newest of master, the open bump PR and <version>;
#   - rebuilds the branch from master each time, changing only local.tf and CHANGELOG.md;
#   - commits through createCommitOnBranch so GitHub signs it (the rulesets require it), on a
#     temporary branch rooted at master, then moves the rolling branch with a lease. The
#     workflow runs one bump at a time, so a lost lease is an error, not a race to retry.
#
# Writes promoted=true to $GITHUB_OUTPUT when an open PR now proposes the version; unset otherwise.
#
# Environment:
#   GH_TOKEN         token that can push branches and open PRs in the Terraform repo
#   TF_REPO          owner/name of the Terraform repo (default coralogix/terraform-coralogix-aws)
#   CONSUMER_REMOTE  clone URL prefix (default https://x-access-token:$GH_TOKEN@github.com/)
set -euo pipefail
shopt -s inherit_errexit 2>/dev/null || true

version=${1:?usage: bump-terraform.sh <version>}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "::error::'$version' is not a version like 1.6.1." >&2; exit 2; }
remote=${CONSUMER_REMOTE:-https://x-access-token:${GH_TOKEN:?GH_TOKEN is required}@github.com/}
repo=${TF_REPO:-coralogix/terraform-coralogix-aws}
base=master
branch=bump/aws-shipper-govcloud
file=modules/coralogix-aws-shipper/local.tf
out=${GITHUB_OUTPUT:-/dev/null}
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT

newer() { [ "$1" != "$2" ] && [ "$(printf '%s\n' "$1" "$2" | sort -V | tail -1)" = "$1" ]; } # A > B
max() { printf '%s\n' "$@" | sort -V | tail -1; }
read_default() { sed -n 's/^ *govcloud_default_version *= *"\([0-9.]*\)".*/\1/p' "$1" | head -1; }

git clone -q --no-tags --branch "$base" "$remote$repo.git" "$work/tf"
cd "$work/tf"
git fetch -q --tags origin

current=$(read_default "$file")
[ -n "$current" ] || { echo "::error::$repo: no govcloud_default_version in $file" >&2; exit 1; }
pending=$current
old=$(git ls-remote origin "refs/heads/$branch" | cut -f1)
pr=$(gh pr list -R "$repo" --head "$branch" --state open --json number --jq '.[0].number // empty')
if [ -n "$old" ]; then
  if ! { git fetch -q origin "$old" && git show "$old:$file" > "$work/pending"; }; then
    echo "::error::$repo: can't read $file from $branch" >&2; exit 1
  fi
  pending=$(max "$current" "$(read_default "$work/pending")")
fi
target=$(max "$pending" "$version")
if ! newer "$target" "$current"; then
  echo "$repo: $base already has GovCloud default $current (>= $version); nothing to do."; exit 0
fi

git checkout -q -B "$branch" "origin/$base"
sed -i.bak -E "s/^( *govcloud_default_version *= *\")[0-9.]+(\")/\1$target\2/" "$file" && rm "$file.bak"
[ "$(read_default "$file")" = "$target" ] || { echo "::error::$repo: failed to set the version in $file" >&2; exit 1; }

# A fix: title releases a patch, and semantic-pull-request needs a matching heading.
latest=$(git tag -l 'v*' | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | sort -V | tail -1)
[ -n "$latest" ] || { echo "::error::$repo: no release tag" >&2; exit 1; }
next=${latest%.*}.$(( ${latest##*.} + 1 ))
awk -v h="## $next" -v v="$target" '
  !done && /^## / {
    print h; print ""
    print "#### **coralogix-aws-shipper**"; print "### 🧰 Bug fixes 🧰"
    print "- Default GovCloud shipper: " v ", the release `template-govcloud.yaml` deploys. GovCloud deployments with no explicit `source_code_version` update the Lambda on the next apply; explicit versions and commercial regions are kept."
    print ""; done=1
  }
  {print}' CHANGELOG.md > CHANGELOG.md.new && mv CHANGELOG.md.new CHANGELOG.md
grep -q "^## $next$" CHANGELOG.md || { echo "::error::$repo: could not add the CHANGELOG entry" >&2; exit 1; }
title="fix: coralogix-aws-shipper: GovCloud default shipper $target"

if [ -n "$old" ] && git diff --quiet "$old" -- . \
    && [ "$(gh api "repos/$repo/commits/$old" --jq .commit.verification.verified)" = true ]; then
  echo "$repo: $branch is already up to date ($target)"
else
  tip=$(git rev-parse "origin/$base")
  tmp=$branch-$(date +%s)-$$
  git push -q origin "$tip:refs/heads/$tmp"
  git diff --name-only "origin/$base" | while read -r f; do
    base64 < "$f" | tr -d '\n' > "$work/b64"
    jq -n --arg path "$f" --rawfile contents "$work/b64" '{path: $path, contents: $contents}'
  done | jq -s . > "$work/additions.json"
  jq -n --arg repo "$repo" --arg tmp "$tmp" --arg oid "$tip" --arg msg "$title" --slurpfile adds "$work/additions.json" \
    '{query: "mutation($input: CreateCommitOnBranchInput!) { createCommitOnBranch(input: $input) { commit { oid } } }",
      variables: {input: {branch: {repositoryNameWithOwner: $repo, branchName: $tmp}, expectedHeadOid: $oid,
                          fileChanges: {additions: $adds[0]}, message: {headline: $msg}}}}' > "$work/commit.json"
  rc=0
  new=$(gh api graphql --input "$work/commit.json" --jq .data.createCommitOnBranch.commit.oid) \
    && git fetch -q origin "refs/heads/$tmp" \
    && git push -q --force-with-lease="refs/heads/$branch:$old" origin "$new:refs/heads/$branch" \
    || rc=$?
  git push -q origin --delete "$tmp" || echo "::warning::$repo: could not delete $tmp" >&2
  [ "$rc" -eq 0 ] || { echo "::error::$repo: could not update $branch (another change moved it?)" >&2; exit 1; }
fi

body="Moves the coralogix-aws-shipper module's GovCloud default from $current to $target, the release \`template-govcloud.yaml\` deploys. $target passed the GovCloud smoke tests.

Opened by coralogix-aws-shipper's ci/govcloud/bump-terraform.sh. Later releases update this PR; merge it after review.

If this conflicts or the CHANGELOG version is taken, start a new manual Publish GovCloud run in coralogix-aws-shipper on master with version $target: it rebuilds this PR from current master."
if [ -n "$pr" ]; then
  gh pr edit "$pr" -R "$repo" --title "$title" --body "$body" >/dev/null \
    || { echo "::error::$repo: pushed, but could not update PR #$pr" >&2; exit 1; }
  echo "$repo: updated PR #$pr ($target)"
else
  gh pr create -R "$repo" --base "$base" --head "$branch" --title "$title" --body "$body" >/dev/null
  echo "$repo: opened a PR ($target)"
fi
echo "promoted=true" >> "$out"
