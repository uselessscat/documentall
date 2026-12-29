# What can be checked here, by what it is about. CI runs these same recipes.

set shell := ["bash", "-euo", "pipefail", "-c"]

# As in GitHub: a forgotten `test.only` fails, and no snapshot is written.
export CI := "true"

reports := "target/reports"

# `check` and CI run the groups; a new check only has to be added here.
lints := "lint-rust lint-viewer"
packages := "package-size package-crate"
tests := "test-rust test-viewer test-browser"
documents := "docs-check docs-export"

# List the recipes
default:
    @just --list --unsorted

# Everything: lint, package, test and docs
[group('check')]
check: (_each "setup-viewer build-viewer" lints packages tests documents)

# The code compiles and its types are right
[group('check')]
lint: (_each lints)

# What is published is complete and within its size
[group('check')]
package: (_each packages)

# All the tests, leaving the reports that `docs` reads
[group('check')]
test: (_each tests)

# The documentation is up to date, and is exported. It needs the reports of `test`
[group('check')]
docs: (_each documents)

# The viewer in `viewer/dist`, which the binary embeds and git ignores: `cargo build` needs it
[group('build')]
build-viewer:
    npm --prefix viewer run build

# Rust: it compiles with the minimum version that Cargo.toml declares
[group('lint')]
lint-rust: _viewer
    cargo "+$(just _minimum-rust)" check --locked --all-targets

# Viewer: Svelte-check, Eslint and format check
[group('lint')]
lint-viewer:
    npm --prefix viewer run check
    npm --prefix viewer run lint
    npm --prefix viewer run format:check

# Viewer: Prettier format
[group('lint')]
format-viewer:
    npm --prefix viewer run format

# The viewer is within its size budget
[group('package')]
package-size: _viewer
    size=$(gzip -c viewer/dist/app.js | wc -c); echo "viewer/dist/app.js: $size of 360000 bytes with gzip"; test "$size" -lt 360000

# The crate includes the viewer build
[group('package')]
package-crate: _viewer
    files=$(cargo package --list --allow-dirty); \
    for file in index.html app.js app.css; do \
        grep -qx "viewer/dist/$file" <<< "$files" || { echo "Not in the crate: viewer/dist/$file"; exit 1; }; \
    done

# Rust, with coverage
[group('test')]
test-rust: _viewer
    rm -f {{ reports }}/rust.*
    run=""; \
    if ! { cargo nextest --version && cargo llvm-cov --version; } &> /dev/null; then \
        command -v mise > /dev/null || { echo "Install cargo-nextest and cargo-llvm-cov"; exit 1; }; \
        run="mise exec cargo:cargo-nextest cargo:cargo-llvm-cov --"; \
    fi; \
    $run cargo llvm-cov nextest --locked --profile ci --lcov --output-path {{ reports }}/rust.info

# Units of the viewer, with coverage
[group('test')]
test-viewer:
    rm -rf {{ reports }}/viewer-unit.xml {{ reports }}/viewer-coverage
    npm --prefix viewer run coverage

# The viewer in a browser, as the binary serves it
[group('test')]
test-browser: _viewer
    rm -f {{ reports }}/viewer-e2e.xml
    cargo build --locked
    npm --prefix viewer run e2e:report

# Every test has its document, and the reports support them. Reviews can be pending, so a branch does not wait for them
[group('docs')]
docs-check: _dall
    ./target/release/dall --root docs check --strict --allow-pending

# Besides, every document was read after the last change: only then the site is published
[group('docs')]
docs-reviewed: _dall
    ./target/release/dall --root docs check --strict

# The site that is published, in target/docs-html, with the guide for agents
[group('docs')]
docs-export: _dall
    ./target/release/dall --root docs export --html target/docs-html
    ./scripts/site.sh target/docs-html

# The bump from origin/main is major, minor, patch or pre-release. Pull requests take it from their label
[group('release')]
version type:
    git fetch --no-tags origin main
    ./scripts/version.sh --target-branch origin/main --type {{ type }}

# Everything that must hold to publish in crates.io, without publishing
[group('release')]
publish-check: release-version release-git check release-crate

# Publish in crates.io, if `publish-check` passes. It cannot be undone
[group('release')]
publish: publish-check
    cargo publish --locked

# crates.io does not have the version of Cargo.toml yet
[group('release')]
release-version:
    version=$(just _version); \
    published=$(curl -fsS --retry 2 https://index.crates.io/do/cu/documentall | jq -r .vers); \
    if grep -qxF "$version" <<< "$published"; then echo "crates.io already has $version: bump the version in Cargo.toml"; exit 1; fi; \
    echo "$version is not in crates.io yet"

# Everything is committed and in origin/main, and the tag of the version has the same crate
[group('release')]
release-git:
    test -z "$(git status --porcelain)" || { echo "There are changes without a commit"; exit 1; }
    git fetch --quiet --no-tags origin main
    test "$(git rev-parse HEAD)" = "$(git rev-parse FETCH_HEAD)" || { echo "HEAD is not origin/main: push or pull first"; exit 1; }
    tag="v$(just _version)"; \
    git fetch --quiet --no-tags origin "refs/tags/$tag" || { echo "origin has no tag $tag: the Tag workflow creates it when the new version reaches main"; exit 1; }; \
    git diff --exit-code --stat FETCH_HEAD HEAD -- Cargo.toml Cargo.lock README.md src tests viewer \
        || { echo "The crate changed after $tag: bump the version"; exit 1; }; \
    echo "HEAD is in origin/main, with the crate of $tag"

# The crate compiles by itself, as whoever installs it will do
[group('release')]
release-crate: _viewer
    cargo publish --dry-run --locked

# Prepare everything (cargo-nextest, cargo-llvm-cov, jq and Node 22 go apart)
[group('setup')]
setup: setup-rust setup-viewer setup-browser

# Coverage tools and the minimum Rust
[group('setup')]
setup-rust:
    rustup component add llvm-tools-preview
    rustup toolchain install "$(just _minimum-rust)" --profile minimal --no-self-update

# Dependencies of the viewer, exactly those of its lockfile
[group('setup')]
setup-viewer:
    npm --prefix viewer ci

# Browser of the tests; `--with-deps` also installs system packages
[group('setup')]
setup-browser *flags:
    cd viewer && npx playwright install {{ flags }} chromium-headless-shell

# Build the viewer if something is newer than its last build.
_viewer:
    if [[ ! -f viewer/dist/index.html || -n $(find viewer/src viewer/index.html viewer/*.ts viewer/*.js viewer/package-lock.json -newer viewer/dist/index.html -print -quit) ]]; then \
        just build-viewer; \
    fi

_dall: _viewer
    cargo build --locked --release

@_version:
    cargo metadata --no-deps --format-version 1 | jq -er '.packages[0].version'

@_minimum-rust:
    cargo metadata --no-deps --format-version 1 | jq -er '.packages[0].rust_version'

# Run each recipe, even after a failure, and sum up.
_each +recipes:
    #!/usr/bin/env bash
    set -uo pipefail
    failed=0 summary=""
    for recipe in {{ recipes }}; do
        printf '\n=== %s\n' "$recipe"
        start=$SECONDS result="ok    "
        just "$recipe" || { result="FAILED" failed=1; }
        summary+="  $result  $recipe ($((SECONDS - start)) s)"$'\n'
    done
    printf '\n=== Summary\n%s' "$summary"
    exit $failed
