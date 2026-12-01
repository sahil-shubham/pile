#!/usr/bin/env bash
# Publishes a signed release (scripts/release-manifest.sh) from its folder (default target/dist) to the
# Cloudflare R2 bucket pile.quest serves:
#   releases/<version>/   each asset, its .minisig, SHA256SUMS and SHA256SUMS.minisig, then latest.json
#   latest.json           at the bucket's root, last: what running piles poll and the site links from
#
#   scripts/publish-r2.sh <version> [dir]                upload, check it through pile.quest
#                                                        (scripts/verify-published.sh), then point latest.json at it
#   scripts/publish-r2.sh <version> --assets-only [dir]  upload releases/<version>/ only
#   scripts/publish-r2.sh <version> --flip [dir]         point latest.json at <version>: dir's latest.json, else the
#                                                        bucket's releases/<version>/latest.json (a rollback)
#
# Credentials: R2_ACCOUNT_ID, R2_ACCESS_KEY_ID, R2_SECRET_ACCESS_KEY (an R2 API token with Object Read & Write
# on the bucket). R2_BUCKET names another bucket (default pile-releases), R2_ENDPOINT another S3 endpoint
# (default https://<account id>.r2.cloudflarestorage.com). curl signs the requests itself (--aws-sigv4): no S3
# client is needed, only curl and jq (and minisign for the check between upload and flip).
#
# A version's files never change once uploaded (pile.quest serves them as immutable): if releases/<version>/
# already holds a different build, it stops. latest.json never moves back to an older version unless
# PILE_FORCE_LATEST=1.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib.sh

usage="usage: scripts/publish-r2.sh <version> [--assets-only | --flip] [dir]"
version=${1:?$usage}
shift
step=all
dir=target/dist
for arg; do
  case $arg in
    --assets-only) step=assets ;;
    --flip) step=flip ;;
    -*) die "$usage" ;;
    *) dir=$arg ;;
  esac
done
is_version "$version" || die "not a version: $version"
endpoint=${R2_ENDPOINT:-https://${R2_ACCOUNT_ID:?set R2_ACCOUNT_ID}.r2.cloudflarestorage.com}
bucket=${R2_BUCKET:-pile-releases}
: "${R2_ACCESS_KEY_ID:?set R2_ACCESS_KEY_ID}" "${R2_SECRET_ACCESS_KEY:?set R2_SECRET_ACCESS_KEY}"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# s3 <curl options...> <key>: one signed request for <key> in the bucket; prints the HTTP status. The
# credentials reach curl on its standard input, never its command line.
s3() {
  local key=${*: -1}
  curl --silent --show-error --retry 3 --aws-sigv4 aws:amz:auto:s3 --config - --write-out '%{http_code}' \
    "${@:1:$#-1}" "$endpoint/$bucket/$key" <<<"user = \"$R2_ACCESS_KEY_ID:$R2_SECRET_ACCESS_KEY\""
}

# put <file> <key>: uploads it, typed and cached as pile.quest serves it.
put() {
  local type cache='public, max-age=31536000, immutable' status
  case $2 in
    *.dmg) type=application/x-apple-diskimage ;;
    *.tar.gz) type=application/gzip ;;
    *.json) type='application/json; charset=utf-8' ;;
    *) type='text/plain; charset=utf-8' ;;
  esac
  [[ $2 != latest.json ]] || cache=no-cache
  status=$(s3 --upload-file "$1" --header "Content-Type: $type" --header "Cache-Control: $cache" --output /dev/null "$2")
  [[ $status == 200 ]] || die "PUT $2: HTTP $status"
  echo "uploaded $2"
}

# get <key> <file>: downloads it; fails if the bucket has no such object.
get() {
  local status
  status=$(s3 --output "$2" "$1")
  case $status in
    200) ;;
    404)
      rm -f "$2"
      return 1
      ;;
    *) die "GET $1: HTTP $status" ;;
  esac
}

# newer <a> <b>: whether version a is newer than b (semver: 0.2.0 > 0.2.0-beta.3 > 0.1.9).
newer() {
  local a=${1%%-*} b=${2%%-*}
  if [[ $a != "$b" ]]; then
    [[ $(printf '%s\n%s\n' "$a" "$b" | sort -V | tail -1) == "$a" ]]
  elif [[ $1 == *-* && $2 == *-* ]]; then
    [[ $1 != "$2" && $(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -1) == "$1" ]]
  else
    [[ $1 != *-* && $2 == *-* ]]
  fi
}

upload() {
  local manifest=$dir/latest.json name line
  [[ -f $manifest && $(jq -r .version "$manifest") == "$version" ]] || die "$manifest isn't $version's"
  # The files here are the ones the manifest describes (they could have been rebuilt since): what's uploaded
  # under releases/<version>/ can't be taken back.
  while read -r line; do
    name=${line#*  }
    [[ -f $dir/$name && "$(sha256 "$dir/$name")  $name" == "$line" ]] ||
      die "$dir/$name isn't the file latest.json describes: run scripts/release-manifest.sh again"
    grep -qxF "$line" "$dir/SHA256SUMS" || die "$dir/SHA256SUMS doesn't list $name as latest.json does"
  done < <(jq -r '.assets[] | "\(.sha256)  \(.name)"' "$manifest")
  if get "releases/$version/latest.json" "$tmp/published.json"; then
    jq -e --slurpfile ours "$manifest" '(.assets | map_values(.sha256)) == ($ours[0].assets | map_values(.sha256))' \
      "$tmp/published.json" >/dev/null ||
      die "releases/$version/ already holds another build of $version, and a version's files never change: publish a new version"
  fi
  for name in $(jq -r '.assets[].name' "$manifest") SHA256SUMS; do
    [[ -f $dir/$name && -f $dir/$name.minisig ]] || die "no $dir/$name or its .minisig"
    put "$dir/$name" "releases/$version/$name"
    put "$dir/$name.minisig" "releases/$version/$name.minisig"
  done
  # Last: the version's own copy of latest.json says all of it is there, and is what a rollback flips to.
  put "$manifest" "releases/$version/latest.json"
}

flip() {
  local manifest=$dir/latest.json current
  if [[ ! -f $manifest || $(jq -r .version "$manifest") != "$version" ]]; then
    manifest=$tmp/latest.json
    get "releases/$version/latest.json" "$manifest" || die "no latest.json for $version, in $dir or the bucket"
  fi
  if get latest.json "$tmp/current.json"; then
    current=$(jq -r .version "$tmp/current.json")
    if newer "$current" "$version" && [[ ${PILE_FORCE_LATEST:-} != 1 ]]; then
      die "latest.json is at $current, newer than $version: left alone (PILE_FORCE_LATEST=1 moves it back)"
    fi
  fi
  put "$manifest" latest.json
  echo "latest.json is $version"
}

case $step in
  assets) upload ;;
  flip) flip ;;
  all)
    upload
    scripts/verify-published.sh "$version" "$dir"
    flip
    ;;
esac
