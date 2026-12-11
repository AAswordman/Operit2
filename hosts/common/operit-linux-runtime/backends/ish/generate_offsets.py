"""Generates iSH assembly offsets using the target compiler without executing target code."""
import argparse
import json
import re
import subprocess
from pathlib import Path


# Extracts target-ABI constants from the upstream static-definition assembly records.
def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument('--command', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    result = subprocess.run(json.loads(args.command.read_text()), check=True, capture_output=True, text=True)
    definitions = []
    for name, value in re.findall(r'\.ascii\s+"->(\w+)\s+[$#]?([^\s]+)', result.stdout):
        definitions.append(f'#define {name} {value}')
    if len(definitions) < 50:
        raise RuntimeError('Target compiler did not emit the required iSH ABI offsets')
    args.output.write_text('\n'.join(definitions) + '\n')


if __name__ == '__main__': main()
