#!/bin/sh
# Adds fake_serial to a PRoot checkout. Usage: patch.sh PROOT_SRC TMP_DIR
set -e
D=$(cd "$(dirname "$0")" && pwd)
SRC=$1
TMP=$2
mkdir -p "$SRC/src/extension/fake_serial"
cp "$D/fake_serial.c" "$SRC/src/extension/fake_serial/"

cd "$SRC/src"
${PYTHON:-python} - <<'PY'
import re

def patch(path, pattern, repl):
    text = open(path).read()
    text, count = re.subn(pattern, repl, text, count=1, flags=re.M)
    if not count:
        raise SystemExit("cannot patch " + path + ": PRoot source changed")
    open(path, "w").write(text)

patch("GNUmakefile", r"^([ \t]*)(extension/link2symlink/link2symlink\.o)",
      r"\1extension/fake_serial/fake_serial.o \\\n\1\2")

patch("cli/cli.c", r"^([ \t]*)(status = launch_process\()",
      r'\1if (getenv("FAKE_TTY"))\n'
      r'\1\tinitialize_extension(tracee, fake_serial_callback, NULL);\n\1\2')

patch("cli/cli.c", r'^(#include ".*\n)',
      r'\1#include "extension/extension.h"\n'
      r'extern int fake_serial_callback(Extension *, ExtensionEvent, intptr_t, intptr_t);\n')
PY
sed -i "s|P_tmpdir|\"$TMP\"|g" path/temp.c
