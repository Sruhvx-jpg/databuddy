# Sprint 0-0B Handoff: CI, Security & Local Gates

## Files Created / Modified

- Supply-chain & policy: `.npmrc`, `deny.toml`, `package.json` (`devDependencies`), `pnpm-lock.yaml`.
- TS tooling: `eslint.config.mjs`, `.prettierrc.json`, `.prettierignore`, `commitlint.config.mjs`, `.lintstagedrc.mjs`.
- Husky gates: `.husky/pre-commit`, `.husky/commit-msg`, `.husky/pre-push` (`chmod +x`, `core.hooksPath=.husky`).
- CI workflows: `.github/workflows/{ci,_rust-lint,_rust-test-coverage,_rust-security,_ts-lint-test,_ts-security,_repo-security,_e2e}.yml`.

## Key Decisions

- Pinned `typescript@^6.0.3` (`typescript-eslint@8.77.0` requires `<6.1.0`) and `prettier@^3.8.1` (matches `packages/contracts` multiline unions cleanly).
- Configured `eslint.config.mjs` with `strictTypeChecked`, `projectService` (`allowDefaultProject` for package tests), `eslint-plugin-security`, and rules banning `any` and raw SQL helpers.
- All third-party GitHub Actions pinned to verified 40-char commit SHAs with `persist-credentials: false` and least-privilege `permissions`.
- `_ts-security.yml` audits `pnpm-lock.yaml` SHA-512 integrity + HTTPS npm registry (since `lockfile-lint` targets npm/yarn), runs `pnpm audit`, `publint`, `attw --profile esm-only`, and guards `apps/web` build.

## Verification Results

1. `pnpm install --frozen-lockfile --ignore-scripts` — PASS
2. `pnpm build && pnpm typecheck && pnpm lint && pnpm format:check && pnpm test` — PASS (3/3 tests, 0 lint/format issues)
3. `pnpm exec publint packages/contracts` — PASS
4. `pnpm exec attw --pack packages/contracts --profile esm-only` — PASS
5. `echo "feat(sprint-0): verify commitlint" | pnpm exec commitlint` — PASS
6. `.husky/{pre-commit,commit-msg,pre-push}` executable & `git config --get core.hooksPath` = `.husky` — PASS

## Remaining Items

- None for Sprint 0-0B. Raise `_rust-test-coverage.yml` `min_coverage` from `0` to `80` in Sprint 3-5.
