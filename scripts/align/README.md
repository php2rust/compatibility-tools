# Handover: name the php2rust repositories by branch

This branch holds the work files. It is not for merge.

## Decision (Daniel, 23 December 2026)

The repositories name each other with `branch = "main"` in place of
`rev = "<hash>"`. `Cargo.lock` records the exact commits. This replaces the
earlier rules about hash pins. The decision of 9 December stays: a repository
in a dependency cycle keeps a `[patch]` entry for its own crates, by path.
No repositories are merged. Nothing is published to crates.io.

Reason: symfony-rs, Twig, DBAL, ORM, guzzle, promises, psr7, async-aws and
CssToInlineStyles depend on each other in cycles, so hash pins cannot agree.

## Files

- `graph.py MIRRORS`: dependency groups, in order, from bare clones.
- `align.py CHECKOUT REPO`: rewrites the manifests of one checkout.
- `simulate.sh WORKDIR [check]`: tests the change on copies, without a push.
- `app/`: a test application with no `[patch]` table.

`simulate.sh` was assembled from the separate commands that gave the results
below. It passed a syntax check, but has not run as one script.

## Results, on the main branches of 23 December (symfony-rs 76eed4ed)

- The app resolves to one copy of each php2rust crate (29 repositories).
- All 57 repositories resolve with no duplicate and no old `rev`.
- Six needed locked crates released first (`socket2`, `icu_*`): async-aws,
  DoctrineMongoDBBundle, monolog-bundle, ux, symfony-rs and Twig.
  `simulate.sh` does this for every repository.
- The own-crate `[patch]` tables that symfony-rs and Twig have are sufficient.
- Nothing was compiled.

## What align.py does not do

- Manifest comments that describe the old pins stay. Correct them by hand:
  `git grep -nE '#.*(\brev\b|revs|pinned|patch)' -- '*Cargo.toml'`.
- README files with old instructions: compatibility-tools (also
  `crates/php2rust-test-support`), doctrine--dbal-rs, symfony--symfony-rs and
  twigphp--Twig-rs.

## Findings

- All repositories must use the same URL and the same `branch`. A `rev` or an
  old repository name for the same commit is a different crate to Cargo.
- doctrine--dbal-rs patches crates.io for its vendored `mysql`, `tiberius`
  and `oracledb`. An application does not get that patch. `align.py` makes
  them path dependencies.
- A repository can merge before the repositories that use it, because those
  still name it by `rev`. The nine repositories in the cycle must move
  together: until all are merged, their main branches do not build together.
