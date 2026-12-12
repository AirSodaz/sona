# Agent navigation

Sona is a Rust workspace with desktop, CLI, MCP, UniFFI, and Android clients. Start with the task index below, then load the matching section of [the agent map](docs/agent-map.md). Paths and commands are relative to the repository root unless specified otherwise.

## Find the task

| Task | Starting map section |
| --- | --- |
| Desktop startup, views, transcript state, auxiliary windows | [Desktop client](docs/agent-map.md#desktop-client) |
| Live or batch transcription, capture, ASR, timing | [Transcription and audio](docs/agent-map.md#transcription-and-audio) |
| History, transcript edits, snapshots, SQLite, retained audio | [History and persistence](docs/agent-map.md#history-and-persistence) |
| ONNX translation, tokenization, beam search | [ONNX translation](docs/agent-map.md#onnx-translation) |
| Sync, CLI, MCP, UniFFI, Android | [Sync and other hosts](docs/agent-map.md#sync-and-other-hosts) |
| Rust/TypeScript contracts, UniFFI methods, design tokens | [Generated contracts and assets](docs/agent-map.md#generated-contracts-and-assets) |
| Focused tests, performance measurements, build entry points | [Verification](docs/agent-map.md#verification) |

## Locate ownership

| Root | Responsibility |
| --- | --- |
| `core/` | Domain types, algorithms, capability ports, domain-owned repositories |
| `application/` | Shared use cases, including the `sona-sync` runtime in `application/sync/` |
| `adapters/` | Inbound APIs and outbound implementations of Core-owned contracts |
| `providers/` | ASR, VAD, punctuation, ONNX translation |
| `platforms/` | Runtime composition and platform clients |
| `tools/` | Developer tooling |

[Cargo.toml](Cargo.toml) lists workspace packages and dependencies. Each package's `[package.metadata.sona] role` is checked against [architecture-policy.mjs](scripts/architecture-policy.mjs). Dependency direction, port placement, host capability differences, and compatibility rules are defined in [architecture.md](docs/architecture.md).

## Work near the change

- Start from one task section and follow its linked caller, use case, port, and implementation. Use scoped searches from [Focused discovery](docs/agent-map.md#focused-discovery) to locate a symbol inside a large file.
- Frontend behavior tests usually live in adjacent `__tests__/` directories. Rust unit tests usually live alongside their implementation. [Verification](docs/agent-map.md#verification) lists focused commands and architecture checks.
- For generated contracts and assets, follow the [source and generator table](docs/agent-map.md#generated-contracts-and-assets).
- [CONTRIBUTING.md](CONTRIBUTING.md) covers contribution conventions. [development.md](docs/development.md) covers toolchains, native dependencies, setup, and source builds.
- Update the relevant map entry when changing an entry point or ownership boundary. Its relative links are checked by `node --test scripts/agent-navigation.test.js`.
