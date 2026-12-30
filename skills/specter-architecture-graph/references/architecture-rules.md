# Specter 6 Architecture Rules

| Rule ID | Check | Target |
|---|---|---|
| `ARCH-GOD-CLASS` | Modules with `>= 20` dependency links | 0 hits |
| `ARCH-CIRCULAR-DEP` | Cycles in the module dependency graph | 0 hits |
| `ARCH-LAYER-BOUNDARY` | Domain layer importing presentation/server layers | 0 hits |
| `ARCH-ORPHAN-ENDPOINT` | Public API routes without test coverage | 0 hits |
| `ARCH-CROSS-DOMAIN` | Excessive cross-domain fan-out (`> 8`) | 0 hits |
| `ARCH-SPOF` | Single points of failure (`>= 20` dependents) | 0 hits |

Run `specter graph <path>` or `specter_code_graph` before and after structural refactors to verify zero regressions.
