# Languages and parsers

fnscope reads source code with tree-sitter grammars behind a plugin seam called
`LanguageAdapter`. Core never branches on a language: it walks files, asks the registry for the
adapter that claims a suffix, and turns the adapter's contract-shaped output into the graph.

This page lists the supported suffixes, describes what an adapter extracts, and explains how to
add a language. The locked adapter contract is `docs/contract/adapter-api.md`; the graph schema
is `docs/contract/rust-api.md`.

## Supported suffixes

fnscope covers **16 file suffixes** with **15 adapter instances** from **12 adapter modules**.
The TypeScript module registers four instances so each grammar (TS, TSX, JS, JSX) has its own
adapter id.

| Suffixes | Adapter id | Adapter module | Grammar crate |
| --- | --- | --- | --- |
| `.ts` | `typescript` | `typescript` | `tree-sitter-typescript` 0.23 |
| `.tsx` | `tsx` | `typescript` | `tree-sitter-typescript` 0.23 |
| `.js` | `javascript` | `typescript` | `tree-sitter-javascript` 0.25 |
| `.jsx` | `jsx` | `typescript` | `tree-sitter-javascript` 0.25 |
| `.rs` | `rust` | `rust` | `tree-sitter-rust` 0.24 |
| `.py` | `python` | `python` | `tree-sitter-python` 0.25 |
| `.go` | `go` | `golang` | `tree-sitter-go` 0.25 |
| `.java` | `java` | `java` | `tree-sitter-java` 0.23.5 |
| `.c` | `c` | `c_lang` | `tree-sitter-c` 0.24.2 |
| `.cpp`, `.cc` | `cpp` | `cpp` | `tree-sitter-cpp` 0.23.4 |
| `.cs` | `csharp` | `csharp` | `tree-sitter-c-sharp` 0.24 |
| `.kt` | `kotlin` | `kotlin` | `tree-sitter-kotlin-ng` 1.1 |
| `.php` | `php` | `php` | `tree-sitter-php` 0.25 |
| `.rb` | `ruby` | `ruby` | `tree-sitter-ruby` 0.23.1 |
| `.swift` | `swift` | `swift` | `tree-sitter-swift` 0.7.4 |

All grammars run on `tree-sitter` 0.25. Kotlin uses `tree-sitter-kotlin-ng` because the older
`tree-sitter-kotlin` pins an incompatible tree-sitter version.

Two schema-only formats are read during a scan but never produce functions:

- `.prisma` — `model` blocks.
- `.sql` — `CREATE TABLE` statements, including foreign keys.

## Default file selection

`ScanOptions::default()` includes:

```text
**/*.ts  **/*.tsx  **/*.js  **/*.jsx  **/*.rs  **/*.py  **/*.go  **/*.java
**/*.c   **/*.cpp  **/*.cc  **/*.cs  **/*.kt  **/*.php **/*.rb  **/*.swift
**/*.prisma  **/*.sql
```

and excludes:

```text
**/node_modules/**  **/dist/**  **/target/**  **/.fnscope/**  **/__pycache__/**
**/*.test.ts  **/*.test.tsx  **/*.spec.ts  **/*.spec.tsx  **/.*/**
```

`scan --include` and `scan --exclude` replace the corresponding default list for one run when
provided; workspace scopes can set their own globs. Early directory pruning skips common build,
cache and virtual-environment directories before reading them.

## What an adapter owns

Each adapter implements `LanguageAdapter`:

| Method | Responsibility |
| --- | --- |
| `id()` | Stable name for diagnostics, such as `typescript` or `rust`. |
| `extensions()` | Lower-case suffixes without the leading dot. |
| `discover(source, relative_path)` | Every callable, sorted by `(line, qualified_name)`, with bare and qualified names, `FnKind`, 1-based line/end line and the exact source slice. |
| `analyze(found, source, known_names)` | Ordered deterministic steps, parameters/signature details, throws/panics as errors, return shape, purity/permissions, callee names and runtime labels. |
| `collect_types(source)` | Object-shaped types declared in the file that return-field resolution can use. |
| `resolve_return_fields(found, types)` | Fill empty return fields from a project-wide type index. |

An adapter returns contract shapes (`DiscoveredFn`, `BodyAnalysis`, `Step`, `ErrorSpec`,
`ReturnShape`) and does not assign final ids, build graph edges or write manifests.

### What core owns

`fnscope-core` stays language-neutral and owns:

- the globset file walk and pruning,
- stable function ids from `make_id(relative_path, qualified_name)`,
- the content hash `ast_hash(source)`,
- the name-to-id map that resolves step callees into `callsFnId` and the reverse `calledBy`
  edges (with `fn_id: None` for external callers),
- manifest assembly and validation.

`fnscope-model`, `fnscope-enrich`, the store and the UI consume the graph and must not grow
language branches.

### Registry rules

- Registration order is stable; the first adapter claiming an extension wins, and later
  registrations never override an earlier claim.
- Extension lookup is case-insensitive and tolerates a leading dot.
- `scan_with_registry` lets a caller inject a private registry instead of the built-in one.
- C++ claims both `.cpp` and `.cc` from one adapter instance.

## Extraction details

### Functions and graph

For every discovered function, the graph records:

- bare and qualified names, `FnKind`, file path, module, 1-based line range and exact source,
- parameters with declared types, `required`, optional default and description,
- ordered execution steps (call, branch, transform and similar) with per-step inputs, output
  and detail,
- return shape, with fields unpacked when a local type is resolvable,
- declared errors with `code`, `status` and `when`,
- purity, permissions, runtime and timeout labels,
- callee names in step order, resolved to `callsFnId` where the target is in the scanned set,
- reverse `calledBy` edges.

Class constructors are listed as functions alongside regular methods.

### Data schemas

A scan also extracts neutral schemas and function-to-schema touchpoints:

- **Prisma** `model` blocks and **SQL** `CREATE TABLE` statements (including foreign keys) via
  text scanners.
- **TypeScript**, **Python**, **Go** and **Rust** models via tree-sitter extraction: exported
  TypeScript interfaces, type aliases and classes; Python Pydantic, SQLAlchemy and dataclass
  classes; exported Go structs; Rust `pub struct`s. Types with at least two fields are kept.
- Each schema carries `origin` (`authored`, `scanned` or `synced`) and `sourceFile` when
  extracted from code. Authored schemas are never modified by a rescan.
- A function that references a model gets a touchpoint (`reads`, `writes`, `creates`,
  `deletes`); when more than one applies, precedence is deletes > creates > writes > reads.
- Relation targets are resolved by name, tolerating a naive plural; unresolved names stay as
  written.

`schema links` and the One Hop / Split / Node views expose these touchpoints. See
`docs/features/schema-scanning/` for the full rules.

## Determinism

The graph builder is deterministic for the same source tree and adapter set:

- discovery is sorted by `(line, qualified_name)`,
- ids are stable per relative path plus qualified name,
- `astHash` is a SHA-256 of the function after comments and all whitespace outside string or
  template literals are stripped (`sha256:<64 hex>`). Formatting-only edits keep the hash, so
  enrichment cache hits survive them.

That is why the enrichment cache is keyed by `astHash` rather than file mtime or line number.

## Adding a language

1. Implement `LanguageAdapter` in a parser module under `crates/fnscope-parser/src/`, owning
   extensions, discovery, signature/parameters, steps, errors, type index contributions, callee
   names and purity/permissions.
2. Register the adapter in `Registry::with_builtin_adapters()` after the existing entries so
   the original first-claim order cannot change.
3. Add unit tests for each extractor category and an integration test that scans a fixture of
   the language into a valid `FnGraph` with resolved call edges.
4. Add the language to a mixed-language fixture so one manifest contains both the new language
   and existing TS/JS functions.
5. Run the workspace tests and keep existing gates green.

Do not add per-language `if` branches to core, the schema, the enricher or the UI. If the
change seems to require editing core, record the mismatch in `docs/drift.md` and raise it as an
architecture issue first. The full recipe and rationale are in
`docs/concepts/language-adapter.md`.

## Limits

- **Kotlin uses `tree-sitter-kotlin-ng`.** The older `tree-sitter-kotlin` pins an incompatible
  tree-sitter version; `-ng` is the grammar actually in use.
- **Runtime labels are carried data, not executors.** `universal` and `node20` describe the
  target environment recorded in the graph for every language; they do not promise Node can
  run that language.
- **Live invocation is limited.** Only Node/TypeScript, Python, Go and Rust have live runners,
  and each has signature limits. The remaining languages are inspected and navigated like any
  other function; invoking them returns the deterministic simulated trace.
- **Cross-file type resolution is best effort.** Types declared inside the scanned set are
  unpacked into return fields; imported or external types fall back to their written names.
- **Constructors are listed as functions.** This is intentional so the graph shows how an
  object is built.
- **Schema extraction is syntax-based.** Dynamic model construction, inheritance tricks or
  framework-specific magic are not inferred.
- **Scanning never executes project code.** Parsing is static; only an explicit live invoke
  runs the target.
- **Node invocation is best effort.** An incompatible Node version falls back to a simulated
  trace with an `error` field. See
  [commands and flags](commands-and-flags.md#invoke-runners) for runner environment variables
  and container sandbox options.

The per-language contracts live under `docs/contract/adapters/`.
