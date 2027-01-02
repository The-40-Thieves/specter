# Contributing to Specter

This guide adds to the [organization contribution guide](https://github.com/The-40-Thieves/.github/blob/main/CONTRIBUTING.md), which covers licensing, pull requests and releases.

## Before your first pull request

- Sign the [Contributor License Agreement](https://github.com/The-40-Thieves/.github/blob/main/CLA.md). CLA Assistant comments on your first pull request with a link. `main` requires its `license/cla` check.
- Sign your commits with SSH or GPG. `main` accepts only commits that GitHub verifies, and all changes arrive through a pull request.
- Report vulnerabilities privately through the [security policy](https://github.com/The-40-Thieves/.github/blob/main/SECURITY.md). Do not open a public issue.
- Follow the [Code of Conduct](https://github.com/The-40-Thieves/.github/blob/main/CODE_OF_CONDUCT.md).

## Local setup

Use a Rust toolchain compatible with the workspace's `rust-version` (see [Cargo.toml](Cargo.toml)), Node.js 22 as in CI, Docker and Gitleaks. Run the [quick start](README.md#quick-start) against a disposable local database. Keep the application and administrative roles separate so isolation tests use the same permissions as the server.

Install the locked JavaScript dependencies with `npm ci --ignore-scripts`. Run `cargo metadata --locked --format-version 1` to check Cargo resolution without rewriting the lock. Build with `npm run build` so the server can serve the MCP Apps bundles.

## Tests and diagnostics

Run the [verification commands](README.md#verification) from the repository root. The web suite needs Chromium and the built Next.js app. Install the browser with `npx --no-install playwright install chromium --only-shell` if Playwright cannot locate it.

- For an analyzer change, start with `cargo test --locked -p specter-analyzer`. Create fixture repositories in temporary directories. Cover incomplete inputs and a successful scan.
- For route changes, exercise both the response and tenant boundaries in [the HTTP tests](crates/specter-server/tests/http_api.rs). Use a test database because migrations and workflows write data.
- For a browser error, use its request ID to find the corresponding log events. See [runtime diagnostics](README.md#runtime-diagnostics) for filters. Exclude request bodies and credentials from logs.
- For a documentation warning, run the Rust documentation gate locally. Open `target/doc/specter_analyzer/index.html` to inspect analyzer contracts.

## Updating dependencies

Change shared Rust requirements in the workspace manifest. Regenerate the lockfile with Cargo and review the packages that changed. For JavaScript, update the owning workspace manifest and the root npm lock together. Repeat the locked installation and build steps from a clean checkout. Never edit integrity fields by hand.

## Reading the score

Run `cargo run --locked --bin specter -- scan . --format json` with the checkout's CLI. Look for `metrics.maintenance_evidence` to identify the revised rubric. Reports without that object predate the revision. Compare revisions with the same binary to isolate code changes. The dimension weights and branch complexity formula are unchanged.

The CLI and both MCP score tools share one analyzer. After changing it, rebuild the executable configured in your MCP client with `cargo build --release --locked --bin specter` and reconnect the Specter server in that client. Running stdio processes keep their old code until restarted. From the repository root, run `node scripts/verify-score-parity.mjs target/release/specter` (append `.exe` on Windows) to compare a fresh server's scan and score pane with the CLI. CI runs this check on the debug build. If the fresh server matches but your client differs, check the configured executable and the scan root.

| Dimension | Evidence and limits |
| --- | --- |
| Complexity | Averages recognized branch nodes per function across the scan. One branch per function or less earns full credit. Review individual complex functions separately. |
| Dependency hygiene | 55 without a recognized lockfile, 92 for lockfile presence, 100 when all supported workspaces also pass the consistency checks and CI specifies frozen installs. |
| Maintainability | Starts at 50. Documentation density earns up to 10 points at 2.5% of source lines. Contributor guidance, automated static checks, test commands with test sources, and documentation builds each earn 10 points. Each file of 600 lines or more deducts 5 points. |

The dependency checks cover root Cargo and npm projects with explicit workspace paths. They compare direct dependencies with locked entries and check registry checksum or integrity metadata. They do not download packages or recompute package digests. Unsupported layouts, including wildcard member paths, can miss the extra credit. The actual locked builds remain essential.

CI evidence comes from direct commands in GitHub Actions push or pull request workflows. Conditional steps, shell wrappers and other CI providers can be missed. These signals describe configuration. Check the workflow run for the actual result.

## Pull request review

Describe the change, the affected contracts and the tests you ran. Include the work order or specification identifier in governed commit subjects. Keep source files under 600 lines. For scanner changes, report the old and new dimensions on the same checkout and explain any change to how evidence is interpreted. Review the scan findings and all six architecture checks before merging.
