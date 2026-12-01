"""Run the real C audio driver with deterministic, failure-injectable IDF stubs."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

EDITOR = Path(__file__).resolve().parents[1]


class AudioDriverTests(unittest.TestCase):
    def test_native_speaker_uses_full_blocks_across_wav_packet_boundaries(self):
        compiler = shutil.which('rustc')
        self.assertIsNotNone(compiler)
        with tempfile.TemporaryDirectory(prefix='operit-speaker-') as directory:
            root = Path(directory)
            source = (EDITOR / 'tests/native/speaker_test.rs').read_text(encoding='utf-8-sig')
            source = source.replace('AUDIO_RS_PATH', (EDITOR.parent / 'board/src/audio.rs').as_posix())
            harness = root / 'speaker.rs'
            harness.write_text(source, encoding='utf-8')
            output = root / ('speaker.exe' if os.name == 'nt' else 'speaker')
            build = subprocess.run([compiler, '--edition=2021', '--test', '-O',
                '--cfg', 'target_os="espidf"', '-Aexplicit_builtin_cfgs_in_flags',
                str(harness), '-o', str(output)], capture_output=True, text=True, timeout=60)
            self.assertEqual(build.returncode, 0, build.stderr)
            result = subprocess.run([str(output)], capture_output=True, text=True, timeout=10)
            self.assertEqual(result.returncode, 0, result.stderr)

    def test_mono_dma_pcm_and_every_partial_init_cleanup(self):
        compiler = shutil.which('gcc') or shutil.which('clang')
        self.assertIsNotNone(compiler, 'A native C compiler is required for driver regression tests')
        native = EDITOR / 'tests/native'
        with tempfile.TemporaryDirectory(prefix='operit-audio-c-') as directory:
            root = Path(directory)
            for name in ['driver/i2s_std.h', 'driver/i2s_pdm.h', 'driver/gpio.h', 'sdkconfig.h', 'esp_attr.h', 'esp_timer.h',
                         'freertos/FreeRTOS.h', 'freertos/task.h', 'freertos/queue.h', 'freertos/semphr.h']:
                header = root / name
                header.parent.mkdir(parents=True, exist_ok=True)
                header.write_text('#include "audio_stubs.h"\n')
            output = root / ('audio-test.exe' if os.name == 'nt' else 'audio-test')
            source = (EDITOR.parent / 'board/operit_board_audio/audio.c').as_posix()
            build = subprocess.run([compiler, '-std=c11', '-O2', '-Wall', '-Wextra',
                '-Wno-unused-parameter', '-Wno-misleading-indentation', '-I', str(root), '-I', str(native),
                '-DAUDIO_SOURCE="' + source + '"', str(native / 'audio_driver_test.c'), '-o', str(output), '-lm'],
                capture_output=True, text=True, timeout=30)
            self.assertEqual(build.returncode, 0, build.stderr)
            result = subprocess.run([str(output)], capture_output=True, text=True, timeout=10)
            self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == '__main__':
    unittest.main()
