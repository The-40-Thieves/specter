# Specter 6 Architecture Rules

| Rule ID | Check | Target |
|---|---|---|
| `ARCH-GOD-CLASS` | Modules with `>= 20` dependency links | 0 hits |
| `ARCH-CIRCULAR-DEP` | Cycles in the module dependency graph | 0 hits |
| `ARCH-LAYER-BOUNDARY` | Domain layer importing presentation/server layers | 0 hits |
| `ARCH-ORPHAN-ENDPOINT` | API and webhook paths without a matching path reference in a test file | 0 hits |
| `ARCH-CROSS-DOMAIN` | Excessive cross-domain fan-out (`> 8`) | 0 hits |
| `ARCH-SPOF` | Single points of failure (`>= 20` dependents) | 0 hits |

Run `specter graph <path>` or `specter_code_graph` before and after structural refactors to verify zero regressions.

The endpoint check compares path segments, ignores query strings and accepts different parameter names. It recognizes test directories and conventional filenames such as `api.spec.ts` and `test_routes.py`. A matching path does not establish method, assertion or branch coverage. The report shows up to five examples for each rule.
