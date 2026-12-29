# Shared by build.sh and build-android.sh. Source it, with SCRIPT_DIR set to this directory.

# fetch_proot DEST TMP_DIR: clones PRoot into DEST and adds fake_serial
fetch_proot() {
    git clone --depth 1 https://github.com/termux/proot "$1"
    python3 "$SCRIPT_DIR/patch.py" "$1" "$2"
}
