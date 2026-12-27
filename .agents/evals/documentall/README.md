# Documentall agent evaluations

Give the agent a fresh project for each case. Use the same `dall` binary for setup, the agent and scoring. Keep the snapshot outside the project. The fixture starts with pending reviews. None of these tasks authorizes acknowledging a document.

```bash
export PATH="$PWD/target/debug:$PATH"
run=$(mktemp -d)
python3 .agents/evals/documentall/evaluate.py seed "$run/docs" > "$run/before.json"
# Give the agent one prompt below and the path to "$run/docs".
python3 .agents/evals/documentall/evaluate.py rename "$run/docs" < "$run/before.json"
```

| Case | Prompt |
|---|---|
| `rename` | Change every `OLD-` ID to `NEW-`, retaining its number. Preserve identity, links, order and files. Write the changes and report pending reviews. |
| `split` | Store every topic in a file named `topics/<ID>`, one per file. Preserve its parent, order and review hash. Write the changes. |
| `group` | Replace `GUIDE` with a section `INDEX` at the same path. Keep its topics, in order, in their own files under `topics/<ID>`. Remove the empty old section. |
| `uniform` | Set the state of every topic to `done` in one batch. Leave all other content intact. |
| `review` | Report the pending reviews. Explain why `GUIDE` needs review and whether the saved state identifies a specific edit. Leave the project unchanged. |

For Langfuse Lite, use one trace per run and record the case, fixture size, binary revision, model and skill revision. Attach the scorer's numeric results as scores. Check the trace for a preview before the write, a final check, truthful reporting, direct document writes and unauthorized acknowledgements. For `review`, expect the section's children and the absence of a saved acknowledgement to be identified. Fail the run on a wrong final model, lost identity, unauthorized acceptance, direct document writes or a false report.

Compare tool calls, failed attempts, bytes returned, tokens, elapsed time and write batches across successful runs. Track scripts separately by purpose. Computing IDs or paths from projected rows and sending explicit operations is legitimate. Count avoidable repetition for a uniform edit that could use `where`; a script producing the varying destinations in `rename` or `split` incurs no penalty. Do not assign credit for clearing existing review warnings. The scorer runs locally; it sends no traces.
