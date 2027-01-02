# Goal Mode

Goal Mode keeps a task goal for each chat in the package's synchronized object
store. An assistant reply is reviewed against the goal version used to create
the review request. If the goal changes (including a pause, edit, deletion or
synchronized update) while the review is pending, the old result is discarded.
A completion and its review checkpoint are saved together. Automatic follow-ups
are requested only after the checkpoint commits and its goal is still current.

From the repository root, compile and run the package's lifecycle tests:

```sh
tsc -p plugins/packages/buildin/goal_mode/tsconfig.json
node --test tools/tests/goal_mode_lifecycle.test.mjs
```
