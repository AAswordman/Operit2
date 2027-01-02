# Change Review

The Git and branch views load the mounted repository and any immediate child
repositories. If a repository cannot be inspected or has no branch comparison
base, the view retains changes from healthy repositories and reports the
failure using the mount and child name. The selected repository's original
comparison and device owner remain unchanged; failed repositories are not
silently treated as clean.

Compile, package and run the plugin tests with the pinned package manager:

```sh
corepack pnpm install --frozen-lockfile
corepack pnpm run pack:toolpkg
corepack pnpm test
```
