# property_graph contract fixtures

`example.json` is the `property_graph` output for `team.csv` with `team.schema.yaml`,
written by:

```bash
ontology-anything extract tests/fixtures/property_graph/team.csv \
  --schema tests/fixtures/property_graph/team.schema.yaml \
  --offline -m strict -f property_graph -o example.json
```

`meta.contract` is `ontology-anything-property-graph` and `meta.contract_version` is
`1.0`. Meta Ontology Lean keeps a copy of `example.json` as its contract.
`tests/property_graph_contract.rs` fails when the output's shape (every key path and
value type) or schema drifts from it. A new optional key keeps the version; renaming or
removing a key raises it. Regenerate the file with the command above when the shape
changes on purpose.

- `team.csv`: `examples/team.csv` with the header `employee,title,product,language,team`.
- `team.schema.yaml`: a schema where `Employee` and `Team` carry an `iri` the user wrote
  and `Product` and `MEMBER_OF` get one from the built-in schema.org table, so the
  example shows both values of `iri_source`.
- `owl-schema.ttl`: an OWL schema with rules the reader cannot hold (`owl:disjointWith`,
  `owl:equivalentClass`, `owl:inverseOf`, a class defined by an `owl:Restriction`); each
  is reported in `meta.warnings`.
