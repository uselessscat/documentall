#!/usr/bin/env bash
# Validate the package version bump against a target branch and an optional
# release label, and optionally create the release tag.
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: scripts/version.sh [OPTIONS]

Validate Cargo.toml's package version against a target branch.

Options:
  --target-branch <ref>    Branch, tag, or commit to compare against (default: main)
  --type <type>            Change type: major, minor, patch, pre-release, build
  --labels <list>          Comma-separated labels, e.g. "version: minor,bug"
  --label <label>          A single label, e.g. "version: minor"
  --require-label <bool>   Fail if label mode has no version label (default: true)
  --create-tag <bool>      Create annotated tag v<version> after validating (default: false)
  --tag-prefix <prefix>    Prefix for the tag name (default: v)
  --manifest-path <path>   Manifest path relative to repo root (default: Cargo.toml)
  -h, --help               Show this help

Modes:
  --type <type>            Direct/local mode; no label is needed.
  --labels/--label         Label mode; exactly one version:* label is required
                           unless --require-label false is passed.

Version label names:
  version: major
  version: minor
  version: patch
  version: pre-release

Change types:
  major        (X+1).0.0
  minor        X.(Y+1).0
  patch        X.Y.(Z+1)
  pre-release  PR version of the next patch, minor, or major, or next pre-release
  build        Same core/pre-release as the target, with +build metadata added

Exit codes: 0 valid (or skipped when label is optional), 1 validation failure,
2 usage or I/O error.
EOF
}

die_usage() {
  echo "error: $*" >&2
  exit 2
}

die_validation() {
  echo "error: $*" >&2
  exit 1
}

trim() {
  local value="$1"
  value="${value#"${value%%[![:space:]]*}"}"
  value="${value%"${value##*[![:space:]]}"}"
  printf '%s' "$value"
}

parse_bool() {
  local name="$1" value="$2"
  case "${value,,}" in
    true|1|yes|on) printf 'true' ;;
    false|0|no|off) printf 'false' ;;
    *) die_usage "$name expects a boolean (true/false), got '$value'" ;;
  esac
}

target_branch="main"
change_type=""
labels=""
have_labels=false
require_label="true"
create_tag="false"
tag_prefix="v"
manifest_path="Cargo.toml"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --target-branch)
      [[ $# -ge 2 ]] || die_usage "--target-branch requires a value"
      target_branch="$2"
      shift 2
      ;;
    --target-branch=*)
      target_branch="${1#*=}"
      shift
      ;;
    --type)
      [[ $# -ge 2 ]] || die_usage "--type requires a value"
      change_type="$2"
      shift 2
      ;;
    --type=*)
      change_type="${1#*=}"
      shift
      ;;
    --labels)
      [[ $# -ge 2 ]] || die_usage "--labels requires a value (use --labels '' for none)"
      labels="$2"
      have_labels=true
      shift 2
      ;;
    --labels=*)
      labels="${1#*=}"
      have_labels=true
      shift
      ;;
    --label)
      [[ $# -ge 2 ]] || die_usage "--label requires a value"
      labels+="${labels:+,}$2"
      have_labels=true
      shift 2
      ;;
    --label=*)
      labels+="${labels:+,}${1#*=}"
      have_labels=true
      shift
      ;;
    --require-label)
      if [[ $# -ge 2 && "$2" != --* ]]; then
        require_label="$(parse_bool --require-label "$2")"
        shift 2
      else
        require_label="true"
        shift
      fi
      ;;
    --require-label=*)
      require_label="$(parse_bool --require-label "${1#*=}")"
      shift
      ;;
    --create-tag)
      if [[ $# -ge 2 && "$2" != --* && ( "${2,,}" =~ ^(true|false|1|0|yes|no|on|off)$ ) ]]; then
        create_tag="$(parse_bool --create-tag "$2")"
        shift 2
      else
        create_tag="true"
        shift
      fi
      ;;
    --create-tag=*)
      create_tag="$(parse_bool --create-tag "${1#*=}")"
      shift
      ;;
    --tag-prefix)
      [[ $# -ge 2 ]] || die_usage "--tag-prefix requires a value"
      tag_prefix="$2"
      shift 2
      ;;
    --tag-prefix=*)
      tag_prefix="${1#*=}"
      shift
      ;;
    --manifest-path)
      [[ $# -ge 2 ]] || die_usage "--manifest-path requires a value"
      manifest_path="$2"
      shift 2
      ;;
    --manifest-path=*)
      manifest_path="${1#*=}"
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      die_usage "unknown option '$1' (try --help)"
      ;;
  esac
done

if [[ -n "$change_type" && "$have_labels" == true ]]; then
  die_usage "use either --type or --labels/--label, not both"
fi
if [[ -z "$change_type" && "$have_labels" == false ]]; then
  die_usage "provide --type <type> or --labels <list>"
fi

if ! git rev-parse --show-toplevel >/dev/null 2>&1; then
  echo "error: not inside a git repository" >&2
  exit 2
fi
repo_root="$(git rev-parse --show-toplevel)"
cd "$repo_root"

if [[ ! -f "$manifest_path" ]]; then
  die_usage "manifest not found: $manifest_path"
fi

resolve_target() {
  local ref="$1"
  if git rev-parse --verify --quiet "${ref}^{commit}" >/dev/null; then
    printf '%s' "$ref"
  elif [[ "$ref" != origin/* ]] && git rev-parse --verify --quiet "origin/${ref}^{commit}" >/dev/null; then
    printf 'origin/%s' "$ref"
  else
    echo "error: target branch/ref '$ref' not found; fetch it first (e.g. git fetch origin $ref)" >&2
    exit 2
  fi
}

target_ref="$(resolve_target "$target_branch")"

# Read a key from a named section of a Cargo.toml string.
manifest_version() {
  local content="$1"
  local version
  version="$(awk '
    function trim(s) { gsub(/^[[:space:]]+|[[:space:]]+$/, "", s); return s }
    /^[[:space:]]*\[/ {
      section = $0
      sub(/[[:space:]]*#.*/, "", section)
      gsub(/^[[:space:]]+|[[:space:]]+$/, "", section)
      gsub(/^\[+|\]+$/, "", section)
      gsub(/[[:space:]]+/, "", section)
      next
    }
    section == "package" && $0 ~ /^[[:space:]]*version[[:space:]]*=/ {
      line = $0
      sub(/^[^=]*=[[:space:]]*/, "", line)
      sub(/[[:space:]]*#.*/, "", line)
      line = trim(line)
      gsub(/^"|"$/, "", line)
      gsub(/^'\''|'\''$/, "", line)
      print line
      exit
    }
  ' <<<"$content")"
  if [[ -z "$version" ]]; then
    version="$(awk '
      function trim(s) { gsub(/^[[:space:]]+|[[:space:]]+$/, "", s); return s }
      /^[[:space:]]*\[/ {
        section = $0
        sub(/[[:space:]]*#.*/, "", section)
        gsub(/^[[:space:]]+|[[:space:]]+$/, "", section)
        gsub(/^\[+|\]+$/, "", section)
        gsub(/[[:space:]]+/, "", section)
        next
      }
      section == "workspace.package" && $0 ~ /^[[:space:]]*version[[:space:]]*=/ {
        line = $0
        sub(/^[^=]*=[[:space:]]*/, "", line)
        sub(/[[:space:]]*#.*/, "", line)
        line = trim(line)
        gsub(/^"|"$/, "", line)
        gsub(/^'\''|'\''$/, "", line)
        print line
        exit
      }
    ' <<<"$content")"
  fi
  printf '%s' "$version"
}

current_content="$(cat "$manifest_path")"
current_version="$(manifest_version "$current_content")"
if [[ -z "$current_version" ]]; then
  die_usage "could not find [package].version in $manifest_path"
fi

target_content="$(git show "${target_ref}:${manifest_path}" 2>/dev/null)" || {
  echo "error: could not read $manifest_path from target '$target_ref'" >&2
  exit 2
}
base_version="$(manifest_version "$target_content")"
if [[ -z "$base_version" ]]; then
  die_usage "could not find [package].version in $manifest_path at $target_ref"
fi

semver_re='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-([0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*))?(\+([0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*))?$'

parse_semver() {
  local version="$1"
  if [[ ! "$version" =~ $semver_re ]]; then
    return 1
  fi
  v_major="${BASH_REMATCH[1]}"
  v_minor="${BASH_REMATCH[2]}"
  v_patch="${BASH_REMATCH[3]}"
  v_pre="${BASH_REMATCH[5]:-}"
  v_build="${BASH_REMATCH[8]:-}"
  return 0
}

if ! parse_semver "$current_version"; then
  die_validation "current version '$current_version' in $manifest_path is not valid SemVer"
fi
cur_major="$v_major" cur_minor="$v_minor" cur_patch="$v_patch" cur_pre="$v_pre" cur_build="$v_build"

if ! parse_semver "$base_version"; then
  die_validation "target version '$base_version' at $target_ref is not valid SemVer"
fi
base_major="$v_major" base_minor="$v_minor" base_patch="$v_patch" base_pre="$v_pre" base_build="$v_build"

# Label mode: derive the change type from version:* labels.
if [[ "$have_labels" == true ]]; then
  selected_type=""
  selected_label=""
  IFS=',' read -r -a raw_labels <<<"$labels"
  for raw in "${raw_labels[@]}"; do
    label="$(trim "$raw")"
    [[ -z "$label" ]] && continue
    case "$label" in
      version:*)
        kind="$(trim "${label#version:}")"
        case "$kind" in
          major|minor|patch) ;;
          pre-release|prerelease) kind="pre-release" ;;
          build) ;;
          *)
            die_validation "unknown version label '$label' (expected: version: major, version: minor, version: patch, version: pre-release)"
            ;;
        esac
        if [[ -n "$selected_type" && "$selected_type" != "$kind" ]]; then
          die_validation "multiple version labels found ('$selected_label' and '$label'); keep only one"
        fi
        selected_type="$kind"
        selected_label="$label"
        ;;
    esac
  done

  if [[ -z "$selected_type" ]]; then
    if [[ "$require_label" == true ]]; then
      die_validation "missing version label (expected one of: version: major, version: minor, version: patch, version: pre-release)"
    fi
    echo "No version label; skipping version validation against '$target_ref'."
    exit 0
  fi
  change_type="$selected_type"
  source_description="label '$selected_label'"
else
  source_description="--type '$change_type'"
fi

case "$change_type" in
  major|minor|patch) ;;
  prerelease|pre-release|pre) change_type="pre-release" ;;
  build) ;;
  *)
    die_usage "unknown change type '$change_type' (expected: major, minor, patch, pre-release, build)"
    ;;
esac

expected=""
ok=false
reason=""

case "$change_type" in
  major)
    expected="$((base_major + 1)).0.0"
    [[ "$current_version" == "$expected" ]] && ok=true
    ;;
  minor)
    expected="${base_major}.$((base_minor + 1)).0"
    [[ "$current_version" == "$expected" ]] && ok=true
    ;;
  patch)
    expected="${base_major}.${base_minor}.$((base_patch + 1))"
    [[ "$current_version" == "$expected" ]] && ok=true
    ;;
  pre-release)
    next_patch="${base_major}.${base_minor}.$((base_patch + 1))"
    next_minor="${base_major}.$((base_minor + 1)).0"
    next_major="$((base_major + 1)).0.0"
    cur_core="${cur_major}.${cur_minor}.${cur_patch}"
    base_core="${base_major}.${base_minor}.${base_patch}"
    if [[ -n "$cur_pre" && ( "$cur_core" == "$next_patch" || "$cur_core" == "$next_minor" || "$cur_core" == "$next_major" ) ]]; then
      ok=true
      expected="pre-release of $next_patch, $next_minor, or $next_major"
    elif [[ -n "$base_pre" && "$cur_core" == "$base_core" && -n "$cur_pre" && "$current_version" != "$base_version" ]]; then
      ok=true
      expected="new pre-release of $base_core"
    elif [[ -n "$base_pre" && "$cur_core" == "$base_core" && -z "$cur_pre" ]]; then
      ok=true
      expected="stable release of $base_core"
    fi
    ;;
  build)
    cur_without_build="${cur_major}.${cur_minor}.${cur_patch}"
    [[ -n "$cur_pre" ]] && cur_without_build+="-${cur_pre}"
    base_without_build="${base_major}.${base_minor}.${base_patch}"
    [[ -n "$base_pre" ]] && base_without_build+="-${base_pre}"
    expected="${base_without_build}+<build>"
    if [[ -n "$cur_build" && "$cur_without_build" == "$base_without_build" && "$current_version" != "$base_version" ]]; then
      ok=true
    fi
    ;;
esac

if [[ "$ok" != true ]]; then
  if [[ -n "$expected" ]]; then
    reason=" (expected $expected)"
  fi
  die_validation "version mismatch for ${source_description}: target '$target_ref' is $base_version, current is $current_version$reason"
fi

echo "Version OK: $base_version -> $current_version ($change_type, $source_description, against $target_ref)"

if [[ "$create_tag" == true ]]; then
  tag="${tag_prefix}${current_version}"

  if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then
    die_validation "cannot create tag '$tag' with uncommitted changes; commit the version bump first"
  fi

  head_content="$(git show "HEAD:${manifest_path}" 2>/dev/null)" || head_content=""
  head_version="$(manifest_version "$head_content")"
  if [[ "$head_version" != "$current_version" ]]; then
    die_validation "cannot create tag '$tag': HEAD has version ${head_version:-<none>} in $manifest_path, working tree has $current_version"
  fi

  if git rev-parse --verify --quiet "refs/tags/${tag}" >/dev/null; then
    die_validation "tag '$tag' already exists"
  fi

  git tag -a "$tag" -m "Release $tag"
  echo "Created tag $tag"
fi
