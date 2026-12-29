"""Import the MOSS example ToolPkgs into a fresh CLI identity and inspect the real registry."""
from argparse import ArgumentParser
from pathlib import Path
from tempfile import TemporaryDirectory

from moss_lifecycle_replay import LocalIdentity


def verify(cli: Path, packages: Path, root: Path):
    client = LocalIdentity(cli, root)
    for name, version, scope in (("moss_jiwen", "0.2.0", "user_times"),
                                 ("moss_margins", "0.1.0", "none"),
                                 ("moss_methods", "0.1.0", "none")):
        alias = "com.operit." + name
        bundle = (packages / f"{name}-{version}.toolpkg").resolve(strict=True)
        client.command(["plugin", "import", str(bundle)])
        description = client.moss("explain", "toolpkg:" + alias)
        assert description["installed"] and description["version"] == version, description
        assert description["mossInputScope"] == scope and description["mossTranscriptRestricted"]
        assert not description["globalToolLifecycle"] and not description["globalPermissionHooks"]
        assert not description["chatPayloadHooksInMoss"]
        client.command(["plugin", "enable", alias])
        assert client.moss("explain", "toolpkg:" + alias)["enabled"]
        client.command(["plugin", "disable", alias])
        assert not client.moss("explain", "toolpkg:" + alias)["enabled"]
        print("PASS import, activation, declared scope and suspension", name, version, flush=True)
    print("PASS", client.calls, "isolated CLI processes")


if __name__ == "__main__":
    parser = ArgumentParser()
    parser.add_argument("cli", type=Path)
    parser.add_argument("packages", type=Path)
    args = parser.parse_args()
    with TemporaryDirectory(prefix="operit-plugins-test-") as target:
        verify(args.cli.resolve(strict=True), args.packages.resolve(strict=True), Path(target).resolve())
