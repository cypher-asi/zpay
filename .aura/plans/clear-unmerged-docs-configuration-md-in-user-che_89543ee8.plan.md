---
name: Clear unmerged docs/configuration.md in user checkout
overview: Resolve the leftover UU index entry for docs/configuration.md in /home/n3o/code/zpay by staging its current working-tree bytes, conflict markers included, without touching any other path, stash or HEAD.
created_at: 2026-12-12T18:42:50Z
author: a52965e8bd66cd6ea29d1fd5b3bfbb013edf81d92914cb37d68abae70f8282e5
machine: local
todos:
- id: baseline
  content: 'Save baseline: sha256, porcelain status, HEAD, stash list, unmerged stage SHAs'
  status: completed
- id: stage
  content: Run git add -- docs/configuration.md in /home/n3o/code/zpay
  status: completed
- id: verify
  content: Verify checksum, no unmerged entries, status diff only on that file, HEAD and stashes unchanged
  status: completed
- id: report
  content: Report commands, before/after checksum and new status line to COO9
  status: completed
---

# Clear unmerged docs/configuration.md in user checkout

Resolve the leftover UU index entry for docs/configuration.md in /home/n3o/code/zpay by staging its current working-tree bytes, conflict markers included, without touching any other path, stash or HEAD.

## Todos

- [x] Save baseline: sha256, porcelain status, HEAD, stash list, unmerged stage SHAs
- [x] Run git add -- docs/configuration.md in /home/n3o/code/zpay
- [x] Verify checksum, no unmerged entries, status diff only on that file, HEAD and stashes unchanged
- [x] Report commands, before/after checksum and new status line to COO9

<!-- end of generated header: edit below -->

## What is there now

Read-only checks in `/home/n3o/code/zpay` show HEAD at `19ca402d`, four existing stashes, 81 staged paths, and one unmerged entry: `UU docs/configuration.md`. `git ls-files -u` lists its three index stages:

- Stage 1 (base): `1f8171988d4e3732b85ca73c274feeb4a9c18a37`
- Stage 2 (ours): `c329759ca6ff0c819c427b9339a2bc7d17035a81`
- Stage 3 (theirs): `38156c39fd9647f1e5e38190e076c74023c023a9`

The working copy's sha256 is `c65a2ee86a81b52dca1225ce217300715b206360240d8c65fb187d8543e3c74a`. `git check-attr -a` reports no attributes for the file, so there is no clean filter, eol conversion or LFS that could change bytes when it is staged.

## The fix

Run `git -C /home/n3o/code/zpay add -- docs/configuration.md`. This replaces the three conflict stages with a single stage-0 entry holding the working tree's exact bytes (markers included). It only writes the index entry for that one path and never writes the working tree, so the file on disk is untouched. The three stage blobs stay in the object database under the SHAs above, so nothing is lost; they can be recovered with `git cat-file -p <sha>`.

No stash, commit, reset, checkout, fetch or pull is run, and no other path is named.

## Verification

- Re-run `sha256sum docs/configuration.md` and confirm it still equals `c65a2ee8…3c74a`.
- Confirm `git ls-files -u` prints nothing and `git hash-object docs/configuration.md` equals the new stage-0 blob from `git ls-files -s docs/configuration.md`.
- Save `git status --porcelain=v1` before and after, and diff them: the only expected change is `UU docs/configuration.md` becoming `M  docs/configuration.md`.
- Confirm `git rev-parse HEAD` is still `19ca402d…` and `git stash list` still shows the same four stashes.

If any check fails, stop and report rather than attempting a repair.
