---
name: Restore 15 staged deletions in user zpay checkout
overview: Bring back the 15 files staged as deleted in /home/n3o/code/zpay, in both the index and working tree, from HEAD 19ca402d, leaving the 9 staged plan files, stashes and HEAD untouched.
created_at: 2026-12-12T18:45:30Z
author: a52965e8bd66cd6ea29d1fd5b3bfbb013edf81d92914cb37d68abae70f8282e5
machine: local
todos:
- id: note
  content: Write the 15 deletions to /tmp/zpay-restored-deletions.txt and save a baseline
  status: completed
- id: recheck
  content: Re-confirm none of the 15 exists in the working tree
  status: completed
- id: restore
  content: git restore --source=HEAD --staged --worktree on the 15 paths
  status: completed
- id: verify
  content: Verify blobs match HEAD, status shows only the 9 plans, HEAD and stashes unchanged
  status: completed
- id: report
  content: Report to COO9, including whether ff-only would go through
  status: completed
---

# Restore 15 staged deletions in user zpay checkout

Bring back the 15 files staged as deleted in /home/n3o/code/zpay, in both the index and working tree, from HEAD 19ca402d, leaving the 9 staged plan files, stashes and HEAD untouched.

## Todos

- [x] Write the 15 deletions to /tmp/zpay-restored-deletions.txt and save a baseline
- [x] Re-confirm none of the 15 exists in the working tree
- [x] git restore --source=HEAD --staged --worktree on the 15 paths
- [x] Verify blobs match HEAD, status shows only the 9 plans, HEAD and stashes unchanged
- [x] Report to COO9, including whether ff-only would go through

<!-- end of generated header: edit below -->

## What is there now

Read-only checks in `/home/n3o/code/zpay` (branch main, HEAD `19ca402d`): `git status --porcelain=v1` lists exactly 24 entries, 15 `D ` staged deletions and 9 `A ` staged `.aura/plans` files. There are no untracked files and no working-tree-only changes. The stash list now has five entries, the newest being COO9's `aura-local-stash-917d29e0…`.

All 15 deleted paths are absent from the working tree, so none holds content of its own and nothing can be overwritten. Each one exists at HEAD with a known blob (for example `scripts/ci-check.sh` at `d84d69d7`, mode 100755).

## The change

- First write the 15 paths with their HEAD mode and blob SHA to `/tmp/zpay-restored-deletions.txt`, and save `git status --porcelain=v1`, the full `git ls-files -s`, HEAD and `git stash list` under `/tmp/zpay-restore-baseline/`.
- Re-check right before acting that none of the 15 exists in the working tree. If one has appeared, leave it out and report it.
- Run `git restore --source=HEAD --staged --worktree -- <the 15 paths>`, naming each path explicitly with no globs. This writes HEAD's content back into both the index and the working tree for those paths only.

## Verification

- For each of the 15, `git ls-files -s` matches `git ls-tree HEAD` (mode and blob) and `git hash-object` of the working file equals that blob.
- `git status --porcelain=v1` shows only the 9 `A ` plan files, and their index entries are unchanged from the baseline.
- HEAD and the stash list are unchanged.

## Will the fast-forward work

`origin/main` is `325ec288`, 11 commits ahead of HEAD, which is its ancestor. None of the 9 staged plan paths exists in `origin/main`, so a two-way fast-forward keeps them as staged additions without a conflict. Once the deletions are restored, the index matches HEAD for every other path, so `git merge --ff-only origin/main` should go through. I will not run it, and I will not fetch. Two restored files, `service_access.rs` and `tests/service_auth.rs`, differ in `origin/main`; the fast-forward will update them normally because they will be clean.
