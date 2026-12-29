#!/usr/bin/env python3
"""Adds fake_serial to a PRoot checkout. Usage: patch.py PROOT_SRC TMP_DIR"""
import re
import shutil
import sys
from pathlib import Path


def insert(path, anchor, replacement):
    """Rewrites the first match of anchor, or stops if PRoot has changed."""
    text, count = re.subn(anchor, replacement, path.read_text(), count=1, flags=re.M)
    if not count:
        sys.exit(f"cannot patch {path}: PRoot source changed")
    path.write_text(text)


def main(proot, tmp_dir):
    src = Path(proot) / "src"

    extension = src / "extension/fake_serial"
    extension.mkdir(parents=True, exist_ok=True)
    shutil.copy(Path(__file__).with_name("fake_serial.c"), extension)

    # Compile the extension
    insert(src / "GNUmakefile",
           r"^([ \t]*)(extension/link2symlink/link2symlink\.o)",
           r"\1extension/fake_serial/fake_serial.o \\\n\1\2")

    # Enable it when FAKE_TTY is set
    cli = src / "cli/cli.c"
    insert(cli,
           r"^([ \t]*)(status = launch_process\()",
           r'\1if (getenv("FAKE_TTY"))' "\n"
           r"\1\tinitialize_extension(tracee, fake_serial_callback, NULL);" "\n"
           r"\1\2")

    # Declare what that call needs, after the first local include
    insert(cli,
           r'^(#include ".*\n)',
           r'\1#include "extension/extension.h"' "\n"
           r"extern int fake_serial_callback(Extension *, ExtensionEvent, intptr_t, intptr_t);" "\n")

    # Android has no usable P_tmpdir
    temp = src / "path/temp.c"
    temp.write_text(temp.read_text().replace("P_tmpdir", f'"{tmp_dir}"'))


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(*sys.argv[1:])
