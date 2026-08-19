# Implementation rules

1. Work on exactly one roadmap task at a time.
2. Before coding, read `ROADMAP.md`, the existing Rust module, and the relevant
   fixtures and tests.
3. Do not change unrelated modules.
4. Never let a provider make a live network call in tests. Use
   `minecraft_core::http::MockHttpClient` with fixtures.
5. Provider API payloads must be represented by fixture JSON in
   `tests/fixtures/<provider>/`.
6. No `unwrap()`/`expect()` in library paths unless an invariant is proven and
   documented. Clippy enforces this (`unwrap_used`, `expect_used`); tests opt
   out explicitly.
7. Do not use `String` for a concept that already has a domain type
   (`ProviderId`, `MinecraftVersion`, `BuildId`, `ArtifactHash`).
8. Provider-specific response structs stay private to their provider module.
9. Only normalized types (`Build`, `Artifact`, ...) may escape a provider.
10. All new functionality requires tests.
11. Before finishing, run:
    ```sh
    cargo fmt --check
    cargo clippy --all-targets --all-features -- -D warnings
    cargo test
    ```
12. Do not tick a roadmap checkbox unless its acceptance criteria pass.
13. If upstream API behavior is unclear: add a TODO to `ROADMAP.md`, add a
    fixture demonstrating the ambiguity, and do not guess silently.
14. No drive-by refactors.
15. One provider or subsystem per PR.
16. Never `println!` from library code. Progress goes through the callback;
    diagnostics go through the optional `tracing` feature.
17. Changing normalized output means regenerating
    `tests/fixtures/compatibility.json` deliberately and reviewing the diff.
