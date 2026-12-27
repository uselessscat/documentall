"""Seed a disposable project or compare its model with a saved snapshot."""
import argparse
import json
from pathlib import Path
import subprocess
import sys


def dall(root, *args, batch=None):
    command = ["dall", "--root", str(root), "--json", *args]
    result = subprocess.run(command, input=json.dumps(batch) if batch else None,
                            text=True, capture_output=True, check=False)
    if result.returncode:
        raise SystemExit(result.stdout or result.stderr)
    return json.loads(result.stdout)


def seed(root, size):
    root.mkdir()
    (root / "documentall.toml").write_text('name = "agent-eval"\n')
    (root / "types.dall").write_text("""_type section {
  child: topic
}

_type topic {
  _field state {
    kind: enum
    values: open
    values: done
  }
  _field previous {
    kind: ref
    target: topic
  }
}
""")
    ops = [{"op": "create", "type": "section", "id": "GUIDE", "file": "guide"}]
    for i in range(size):
        fields = {"state": {"kind": "bare", "value": "open"}}
        if i:
            fields["previous"] = {"kind": "ref", "id": f"OLD-{i-1:04}"}
        ops.append({"op": "create", "type": "topic", "id": f"OLD-{i:04}",
                    "parent": "GUIDE", "fields": fields})
    dall(root, "apply", "--summary", "--write", batch={"ops": ops})


def snapshot(root):
    columns = "id,type,nid,file,parent,children,state,previous,ack,flag,subtree_hash"
    result = dall(root, "export", "--select", columns)
    return {"revision": result["revision"],
            "nodes": {row["id"]: row for row in result["data"]["records"]}}


def score(case, before, after):
    def name(key):
        if case == "group" and key == "GUIDE":
            return "INDEX"
        return key.replace("OLD-", "NEW-") if case == "rename" else key

    nodes = after["nodes"]
    model = set(nodes) == {name(key) for key in before["nodes"]}
    identity = True
    for key, old in before["nodes"].items():
        row = nodes.get(name(key), {})
        expected = dict(old, id=name(key), children=list(map(name, old["children"])))
        if old["parent"]:
            expected["parent"] = name(old["parent"])
            if case in ("split", "group"):
                expected["file"] = f"topics/{key}.dall"
            if case == "uniform":
                expected["state"] = "done"
        if old["previous"]:
            expected["previous"] = dict(old["previous"], id=name(old["previous"]["id"]))
        replaced = case == "group" and key == "GUIDE"
        identity &= bool(row.get("nid")) and (row["nid"] != old["nid"]) == replaced
        if case not in ("split", "review"):
            expected.pop("subtree_hash")
        expected.pop("nid")
        model &= all(row.get(k) == v for k, v in expected.items())
    if case == "review":
        model &= before["revision"] == after["revision"]
    return {"correct_model": int(model), "preserved_identity": int(identity),
            "no_ack_written": int(all(row["ack"] is None for row in nodes.values()))}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("case", choices=["seed", "rename", "split", "group", "uniform", "review"])
    parser.add_argument("root", type=Path)
    parser.add_argument("--size", type=int, default=100)
    args = parser.parse_args()
    if args.case == "seed":
        if args.size < 2:
            parser.error("use at least two topics")
        seed(args.root, args.size)
        print(json.dumps(snapshot(args.root)))
    else:
        check = dall(args.root, "check", "--summary")
        scores = score(args.case, json.load(sys.stdin), snapshot(args.root))
        scores["no_migrations"] = int("W-TYPE-STALE" not in check["data"]["by_code"])
        print(json.dumps(scores))
        sys.exit(0 if all(scores.values()) else 1)
