# termux-ttyusb

Use a CH340 or CP210x USB serial adapter as `/dev/ttyUSB0` in Termux, without root.

Needs: 64-bit ARM, the Termux:API app and an OTG connection.

```sh
pkg update && pkg upgrade
apt install ./termux-ttyusb_*_aarch64.deb
ttyusb python -m esptool --chip auto --port /dev/ttyUSB0 read-mac
```

## While it runs

Stay in Termux until the command finishes, so Android does not kill or
pause it, especially while flashing. Run `termux-wake-lock` first to keep the
phone awake (`termux-wake-unlock` when done), and do not unplug the cable.
If it still gets killed, turn off battery optimisation for Termux.

Experimental: CP210x support has not been tested on hardware.
CH340 and single-port CP210x only, 8N1 only, no CTS/DSR/DCD input or break signal.

License: GPL-2.0-or-later. `proot/build.sh` builds a modified copy of termux/proot.
