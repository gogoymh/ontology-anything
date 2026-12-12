# auto-ontology-mcp contract fixtures

Copied from [auto-ontology-mcp](https://github.com/gogoymh/auto-ontology-mcp) at commit
`19bf2acc98cd5ecc785cbe6d7e833688ccbabb0d`. `tests/aom_contract.rs` checks the
`auto_ontology_mcp` output against them.

- `tool_schemas.json`: the JSON Schema of the arguments of `define_entity`, `add_records`,
  `save_concept`, `save_passages` and `save_glossary`, as the FastMCP server lists them
  (`build_server().list_tools()`, each tool's `parameters`).
- `export_ontology.json`: an `export_ontology(format="json")` document from a knowledge
  store holding `Organization`, `Project` (with `owner: ref:Organization`) and `Person`
  (with `employer: ref:Organization` and `leads: ref:Project`) plus one concept. The
  datasource URL is replaced with a placeholder.

To refresh, run in the auto-ontology-mcp checkout (with `AUTO_ONTOLOGY_HOME` pointing at
a scratch folder) and copy the results here with the new commit hash:

```python
import asyncio, json
from auto_ontology_mcp.server import build_server
tools = asyncio.run(build_server().list_tools())
names = {"define_entity", "add_records", "save_concept", "save_passages", "save_glossary"}
print(json.dumps({t.name: t.parameters for t in tools if t.name in names}, indent=2, sort_keys=True))
```

Bump `CONTRACT_VERSION` in `src/serializer/auto_ontology_mcp.rs` when the output shape changes.
