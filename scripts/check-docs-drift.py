#!/usr/bin/env python3
"""Check the agent references against the dall binary built from this checkout.

The skill references under `.agents/skills/documentall/references/` state the
version of `dall` they apply to and `examples.md` promises validated examples.
This script fails when the binary version differs from Cargo.toml, when a
reference declares another version, or when any documented example stops
behaving as described.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REFERENCES = ROOT / ".agents" / "skills" / "documentall" / "references"


class DriftFailure(Exception):
    pass


def require(condition: bool, message: str) -> None:
    if not condition:
        raise DriftFailure(message)


def manifest_version() -> str:
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    package = re.search(r"(?ms)^\[package\]\s*\n(.*?)(?=^\[|\Z)", text)
    require(package is not None, "Cargo.toml has no [package] section")
    version = re.search(r'(?m)^version\s*=\s*"([^"]+)"', package.group(1))
    require(version is not None, "Cargo.toml has no [package].version")
    return version.group(1)


def binary_version(binary: Path) -> str:
    proc = subprocess.run([str(binary), "--version"], text=True, capture_output=True)
    require(
        proc.returncode == 0,
        f"`{binary} --version` failed with exit {proc.returncode}: {proc.stderr.strip()}",
    )
    match = re.search(r"\b(\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?)\s*$", proc.stdout.strip())
    require(match is not None, f"unexpected `dall --version` output: {proc.stdout!r}")
    return match.group(1)


def check_versions(binary: Path) -> str:
    expected = manifest_version()
    actual = binary_version(binary)
    require(
        actual == expected,
        f"binary version {actual} does not match Cargo.toml version {expected}; "
        "build the binary from this checkout",
    )

    references = sorted(REFERENCES.glob("*.md"))
    require(references != [], f"no references found under {REFERENCES}")
    for path in references:
        text = path.read_text(encoding="utf-8")
        versions = set(
            re.findall(r"`dall`\s+(\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?)", text)
        )
        require(
            versions != set(),
            f"{path.relative_to(ROOT)} does not declare the `dall` version it applies to",
        )
        wrong = sorted(versions - {actual})
        require(
            not wrong,
            f"{path.relative_to(ROOT)} declares `dall` {', '.join(wrong)} but the "
            f"compiled binary is {actual}",
        )
    return actual


def run(
    binary: Path,
    root: Path,
    *args: str,
    expect: int = 0,
    json_output: bool = False,
):
    proc = subprocess.run(
        [str(binary), "--root", str(root), *args],
        text=True,
        capture_output=True,
    )
    command = " ".join(("dall", *args))
    if proc.returncode != expect:
        raise DriftFailure(
            f"`{command}` exited {proc.returncode}, expected {expect}\n"
            f"stdout:\n{proc.stdout}\nstderr:\n{proc.stderr}"
        )
    if not json_output:
        return proc.stdout
    try:
        return json.loads(proc.stdout)
    except json.JSONDecodeError as error:
        raise DriftFailure(
            f"`{command}` did not return JSON: {error}\nstdout:\n{proc.stdout}"
        ) from error


def project(root: Path, name: str, config: str = "") -> None:
    root.mkdir(parents=True, exist_ok=True)
    (root / "documentall.toml").write_text(
        f'name = "{name}"\n{config}', encoding="utf-8"
    )


def section(text: str, title: str) -> str:
    marker = f"## {title}\n"
    require(marker in text, f"examples.md is missing section {title!r}")
    start = text.index(marker) + len(marker)
    end = text.find("\n## ", start)
    return text[start:] if end < 0 else text[start:end]


def block(sec: str, language: str, *, index: int = 0) -> str:
    pattern = re.compile(
        rf"^(`{{3,}}){re.escape(language)}[ \t]*\n(.*?)^\1[ \t]*$",
        re.MULTILINE | re.DOTALL,
    )
    matches = list(pattern.finditer(sec))
    require(
        len(matches) > index,
        f"expected a {language!r} code block in examples.md section",
    )
    return matches[index].group(2).rstrip("\n") + "\n"


def subtree_hash(binary: Path, root: Path, node: str) -> str:
    context = run(binary, root, "context", node, "--json", json_output=True)
    require(context.get("ok") is True, f"context {node} failed: {context}")
    match = re.search(r"^subtree_hash: (h2_[0-9a-f]+)$", context["data"]["text"], re.M)
    require(match is not None, f"context {node} did not expose subtree_hash")
    return match.group(1)


def check_profile_example(binary: Path, examples: str, base: Path) -> None:
    root = base / "profile"
    project(root, "example-profile")
    profile = block(section(examples, "Profile: custom type, local type, and check"), "text")
    (root / "types").mkdir(parents=True)
    (root / "types" / "profile.dall").write_text(profile, encoding="utf-8")

    schema = run(binary, root, "schema", "--json", json_output=True)
    require(schema.get("ok") is True, f"profile example schema failed: {schema}")
    types = schema["data"]["types"]
    require("app::req" in types, "profile example did not declare app::req")
    require(
        "approved_has_level" in types["app::req"].get("checks", {}),
        "profile example did not declare the approved_has_level check",
    )

    result = run(binary, root, "check", "--json", json_output=True)
    require(result.get("ok") is True, f"profile example check failed: {result}")
    require(result["diagnostics"] == [], f"profile example has diagnostics: {result['diagnostics']}")


def check_document_example(binary: Path, examples: str, base: Path) -> None:
    root = base / "document"
    project(root, "example-document")
    document = block(
        section(examples, "Document: requirement with child and acknowledgement"), "text"
    )
    (root / "docs").mkdir(parents=True)
    (root / "docs" / "REQ-1.dall").write_text(document, encoding="utf-8")

    result = run(binary, root, "check", "--strict", "--json", json_output=True)
    require(result.get("ok") is True, f"document example strict check failed: {result}")
    formatted = run(binary, root, "fmt", "--check", "--json", json_output=True)
    require(formatted.get("ok") is True, f"document example fmt --check failed: {formatted}")


def check_apply_example(binary: Path, examples: str, base: Path) -> None:
    root = base / "apply"
    project(root, "example-apply")
    ops = block(section(examples, "Apply: create linked nodes and a child"), "json")
    (root / "ops.json").write_text(ops, encoding="utf-8")

    dry = run(binary, root, "apply", "--dry-run", "--ops", "ops.json", "--json", json_output=True)
    require(dry.get("ok") is True, f"apply example dry-run failed: {dry}")
    require(not (root / "docs").exists(), "apply --dry-run created the docs folder")

    written = run(binary, root, "apply", "--write", "--ops", "ops.json", "--json", json_output=True)
    require(written.get("ok") is True, f"apply example write failed: {written}")

    result = run(binary, root, "check", "--json", json_output=True)
    require(result.get("ok") is True, f"apply example check failed: {result}")
    missing_acks = {
        diagnostic.get("node")
        for diagnostic in result["diagnostics"]
        if diagnostic.get("code") == "W-ACK-MISSING"
    }
    require(
        {"DEC-1", "REQ-1"} <= missing_acks,
        f"apply example did not report pending acknowledgements for DEC-1 and REQ-1: {result['diagnostics']}",
    )

    for node in ("DEC-1", "REQ-1"):
        current = subtree_hash(binary, root, node)
        ack = run(
            binary,
            root,
            "ack",
            node,
            "--at",
            current,
            "--json",
            json_output=True,
        )
        require(ack.get("ok") is True, f"apply example ack {node} failed: {ack}")

    final = run(binary, root, "check", "--strict", "--json", json_output=True)
    require(final.get("ok") is True, f"apply example final strict check failed: {final}")


def check_external_example(binary: Path, examples: str, base: Path) -> None:
    root = base / "external"
    sec = section(examples, "Document that depends on an external file")
    config = block(sec, "toml")
    text = block(sec, "text")
    project(root, "example-external", config)

    marker = re.search(r"(?m)^rule RULE-1\s*\{", text)
    require(marker is not None, "external example has no rule RULE-1 document")
    definitions = text[: marker.start()]
    document = text[marker.start() :]
    require("_type rule" in definitions, "external example has no rule profile definition")
    (root / "types").mkdir(parents=True)
    (root / "types" / "rule.dall").write_text(definitions, encoding="utf-8")

    target_match = re.search(r'(?m)^\s*_test:\s*"([^"]+)"', document)
    url_match = re.search(r'(?m)^\s*url:\s*"([^"]+)"', document)
    require(target_match is not None, "external example document has no _test target")
    require(url_match is not None, "external example document has no url field")
    target = target_match.group(1)

    ops = {
        "ops": [
            {
                "op": "create",
                "file": "docs/RULE-1.dall",
                "type": "rule",
                "id": "RULE-1",
                "fields": {
                    "url": {"kind": "string", "value": url_match.group(1)},
                    "_test": {"kind": "string", "value": target},
                },
            }
        ]
    }
    (root / "ops.json").write_text(json.dumps(ops) + "\n", encoding="utf-8")
    created = run(binary, root, "apply", "--write", "--ops", "ops.json", "--json", json_output=True)
    require(created.get("ok") is True, f"external example create failed: {created}")

    missing = run(binary, root, "check", "--json", json_output=True)
    require(missing.get("ok") is True, f"external example missing-copy check failed: {missing}")
    require(
        any(
            diagnostic.get("code") == "W-TEST-NOT-FOUND"
            and diagnostic.get("node") == "RULE-1"
            for diagnostic in missing["diagnostics"]
        ),
        f"missing copy was not reported as W-TEST-NOT-FOUND: {missing['diagnostics']}",
    )

    asset = root / "assets" / "spec.txt"
    asset.parent.mkdir(parents=True)
    asset.write_text("first copy\n", encoding="utf-8")
    present = run(binary, root, "check", "--json", json_output=True)
    require(
        not any(
            diagnostic.get("code") == "W-TEST-NOT-FOUND"
            for diagnostic in present["diagnostics"]
        ),
        f"copy present still reports W-TEST-NOT-FOUND: {present['diagnostics']}",
    )
    current = subtree_hash(binary, root, "RULE-1")
    ack = run(binary, root, "ack", "RULE-1", "--at", current, "--json", json_output=True)
    require(ack.get("ok") is True, f"external example ack failed: {ack}")
    strict = run(binary, root, "check", "--strict", "--json", json_output=True)
    require(strict.get("ok") is True, f"external example strict check failed: {strict}")

    asset.write_text("second copy\n", encoding="utf-8")
    changed = run(binary, root, "check", "--json", json_output=True)
    require(changed.get("ok") is True, f"external example changed-copy check failed: {changed}")
    require(
        any(
            diagnostic.get("code") == "W-REF-STALE"
            and diagnostic.get("node") == "RULE-1"
            for diagnostic in changed["diagnostics"]
        ),
        f"changed copy did not stale RULE-1 acknowledgement: {changed['diagnostics']}",
    )
    rejected = run(
        binary, root, "check", "--strict", "--json", expect=1, json_output=True
    )
    require(rejected.get("ok") is False, f"changed copy passed strict check: {rejected}")


def main() -> int:
    binary = Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "target" / "debug" / "dall").resolve()
    try:
        require(binary.is_file(), f"binary not found: {binary}")
        require(os.access(binary, os.X_OK), f"binary is not executable: {binary}")
        version = check_versions(binary)
        examples = (REFERENCES / "examples.md").read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory(prefix="dall-docs-drift-") as temporary:
            base = Path(temporary)
            check_profile_example(binary, examples, base)
            check_document_example(binary, examples, base)
            check_apply_example(binary, examples, base)
            check_external_example(binary, examples, base)
    except DriftFailure as failure:
        print(f"docs drift: {failure}", file=sys.stderr)
        return 1
    print(f"docs drift ok: references and examples match dall {version}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
