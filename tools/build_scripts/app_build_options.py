"""Shared build switches for local LLM engines and chat display projection."""

import argparse
import os
from pathlib import Path


def add_app_build_options(parser: argparse.ArgumentParser) -> None:
    """Expose independent engine switches on platform build entry points."""
    parser.add_argument("--without-llama", action="store_true", help="Skip downloading and compiling llama.cpp")
    parser.add_argument("--without-mnn", action="store_true", help="Skip downloading and compiling MNN")
    parser.add_argument("--enable-chat-message-projection", action="store_true", help="Enable plugin display projection (disabled by default)")


def apply_app_build_options(args: argparse.Namespace) -> None:
    """Pass explicit opt-outs through Flutter and Cargo to the native Host build."""
    if args.without_llama:
        os.environ["OPERIT_ENABLE_LLAMA"] = "0"
    if args.without_mnn:
        os.environ["OPERIT_ENABLE_MNN"] = "0"
    # Windows' outer build must observe option changes before Cargo can do so.
    marker = Path(__file__).resolve().parents[2] / "apps/flutter/app/build/native-inference-options.txt"
    value = "\n".join(f"{name}={os.environ.get(name, '1')}" for name in ("OPERIT_ENABLE_LLAMA", "OPERIT_ENABLE_MNN")) + "\n"
    marker.parent.mkdir(parents=True, exist_ok=True)
    if not marker.exists() or marker.read_text(encoding="utf-8") != value:
        marker.write_text(value, encoding="utf-8")


def flutter_build_options(args: argparse.Namespace) -> list[str]:
    """Select the display projection constant for this Flutter compilation."""
    return [f"--dart-define=OPERIT_CHAT_MESSAGE_PROJECTION={str(args.enable_chat_message_projection).lower()}"]
