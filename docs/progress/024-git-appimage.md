# 024-git-appimage

## A. Pull first (done)
- `Repo::replaceable` / `Repo::push(replace)` in `crates/engine/src/vcs/remote.rs`; `vcs.push` takes `replace`, not `force`.
- Scenes `vcs-pull-first`, `vcs-force-push`.
- Box: `cargo te vcs` 126 passed, app vcs 2 passed, `cargo xtask vcs` 21/21; theme-check has 1 problem in `viewer3d/studio.rs`, untouched here.

## B. AppImage
- in work
