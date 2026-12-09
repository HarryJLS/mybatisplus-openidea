# Upstream SDK

Source: https://github.com/l0ng-ai/openidea

Release: `v0.1.59`, commit `a3e38ce19db4029b4548306f6d311660d5ba2e4c`.

Plugin WIT API: `openidea:plugin@1.22.0`.

The upstream `src/`, `wit/` and `Cargo.toml` are vendored unchanged. Upstream
tests, docs and lockfile are omitted. The workspace lockfile pins dependencies.
The vendored SDK permits reproducible builds without a Git dependency or a
local OpenIDEA source checkout. The upstream Apache-2.0 license is retained.
