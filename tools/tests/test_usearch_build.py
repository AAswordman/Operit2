"""Exercise module caching and source ZIP extraction without downloading or compiling."""
from contextlib import ExitStack
import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import zipfile

SPEC = importlib.util.spec_from_file_location("usearch_build", Path(__file__).resolve().parents[2] /
    "plugins/packages/buildin/character_cards/vendor/usearch/build.py")
BUILD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BUILD)


class USearchBuildTests(unittest.TestCase):
    """Run the production build against observable temporary inputs and compiler output."""
    def test_cache_rebuilds_changes_and_never_publishes_failed_compilation(self):
        """Cover input changes, missing or damaged output, example recreation and compiler failure."""
        with tempfile.TemporaryDirectory() as temporary, ExitStack() as patches:
            root = Path(temporary)
            here = root / "plugins/packages/buildin/character_cards/vendor/usearch"
            here.mkdir(parents=True)
            (here / "index.cpp").write_text("adapter")
            source = root / "operit-usearch-build" / ("USearch-" + BUILD.REVISION)
            output = here.parent.parent / "resources/usearch.wasm"
            example = root / "plugins/packages/examples/toolpkg_usearch_demo/modules/usearch.wasm"
            for name, value in [("ROOT", root), ("HERE", here)]:
                patches.enter_context(patch.object(BUILD, name, value))
            patches.enter_context(patch.object(BUILD.tempfile, "gettempdir", return_value=str(root)))
            patches.enter_context(patch.dict(BUILD.os.environ, {"EMXX": "test-em++"}))
            def download(url, destination):
                """Provide an actual pinned source ZIP at the production download boundary."""
                self.assertEqual(url, "https://codeload.github.com/unum-cloud/USearch/zip/" + BUILD.REVISION)
                with zipfile.ZipFile(destination, "w") as package:
                    package.writestr("USearch-" + BUILD.REVISION + "/c/lib.cpp", "source")
            patches.enter_context(patch.object(BUILD.urllib.request, "urlretrieve", side_effect=download))
            compiler = patches.enter_context(patch.object(BUILD.subprocess, "run",
                side_effect=lambda command, **kwargs: Path(command[command.index("-o") + 1]).write_bytes(b"wasm")))
            BUILD.build()
            self.assertEqual((source / "c/lib.cpp").read_text(), "source")
            example.unlink()
            BUILD.build()
            self.assertEqual(compiler.call_count, 1)
            self.assertEqual(example.read_bytes(), output.read_bytes())
            for mutate in [lambda: output.unlink(), lambda: output.write_bytes(b"damaged"),
                           lambda: (here / "index.cpp").write_text("changed")]:
                mutate()
                BUILD.build()
            self.assertEqual(compiler.call_count, 4)
            self.assertEqual(output.read_bytes(), example.read_bytes())
            state = here.parent.parent / ".cache/usearch-build.json"
            state.unlink()
            example.unlink()
            compiler.side_effect = subprocess.CalledProcessError(1, "test-em++")
            with self.assertRaises(subprocess.CalledProcessError): BUILD.build()
            self.assertFalse(state.exists())
            self.assertFalse(example.exists())



if __name__ == "__main__":
    unittest.main()
