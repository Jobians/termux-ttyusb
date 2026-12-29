# termux-ttyusb

Use a CH340, CP210x, FT232R or CDC-ACM USB serial device as `/dev/ttyUSB0` in Termux, without root.

## Requirements

- Android phone with 64-bit ARM (`uname -m` shows `aarch64`)
- [Termux](https://github.com/termux/termux-app) and the [Termux:API app](https://github.com/termux/termux-api), both installed from the same source (F-Droid or GitHub)
- USB OTG adapter or cable
- A board or adapter with a supported chip:

| Chip | USB ID | Status |
|---|---|---|
| CH340 | `1a86:7523` | Tested with ESP32 |
| CP210x (single port) | `10c4:ea60` | Not tested on hardware |
| FTDI FT232R | `0403:6001` | Not tested on hardware |
| CDC-ACM (native USB, CH343, CH9102) | Any | Not tested on hardware |

## Installation

In Termux:

```sh
pkg update
curl -fLO https://github.com/Jobians/termux-ttyusb/releases/download/v0.3.1/termux-ttyusb_0.3.1_aarch64.deb
apt install ./termux-ttyusb_0.3.1_aarch64.deb
```

Other versions are on the [Releases page](../../releases).

## Usage

```sh
ttyusb COMMAND [ARGS...]
```

Plug in your device, put `ttyusb` in front of the command you would normally run, and use `/dev/ttyUSB0` as the port. Tap **Allow** when Android asks for USB access.

### Serial monitor

Read from and type to a board, router console or other serial device. Set the baud rate your device uses.

```sh
pkg install python
pip install pyserial
ttyusb python -m serial.tools.miniterm /dev/ttyUSB0 115200
```

Exit with `Ctrl+]`.

### Your own tool or script

Any program that opens a serial port path can be tried the same way:

```sh
ttyusb python your_script.py    # open /dev/ttyUSB0 in the script
ttyusb your-tool --port /dev/ttyUSB0
```

### Example: flashing an ESP32 with esptool

```sh
pkg install python python-pip python-cryptography
pip install esptool
ttyusb python -m esptool --port /dev/ttyUSB0 read-mac
```

Back up the flash before writing:

```sh
ttyusb python -m esptool --port /dev/ttyUSB0 --baud 460800 read-flash 0 ALL backup.bin
```

Restore a full backup (this overwrites the flash):

```sh
ttyusb python -m esptool --port /dev/ttyUSB0 --baud 460800 write-flash 0 backup.bin
```

## Choosing a device

If more than one USB device is connected, choose one:

```sh
termux-usb -l
ttyusb -d /dev/bus/usb/001/002 COMMAND
```

## While it runs

Stay in Termux until the command finishes, so Android does not kill or pause it, especially while flashing. Run `termux-wake-lock` first to keep the phone awake (`termux-wake-unlock` when done), and do not unplug the cable. If it still gets killed, turn off battery optimisation for Termux.

## Troubleshooting

- **`no USB device found`**: check the cable and OTG adapter. Some cables only charge.
- **`ttyusb-proot is out of date`**: run `sh proot/build.sh` again, so that it matches `ttyusb`.
- **`bridge did not start`**: read the message below it, and check that the Termux:API app is installed.
- **ESP32: `Failed to connect` from esptool**: hold **BOOT**, tap **EN**, release **BOOT**, and add `--before no-reset`.
- **`Failed to get VID/PID`**: this note from esptool is harmless.

The bridge log is in `$TMPDIR/ttyusb.log`. It only holds errors unless you turn on event logging:

```sh
TTYUSB_DEBUG=1 ttyusb COMMAND [ARGS...]
```

This also logs speed changes, DTR/RTS, break and byte counts (not the data itself). Include the log when reporting a problem.

## Limitations

- 8N1 only
- No CTS, DSR or DCD input, and no flow control calls (`tcflow`)
- One board at a time
- FT232R is the only FTDI chip supported
- A native USB board that reconnects on reset ends the session

## License

GPL-2.0-or-later. `proot/build.sh` builds a modified copy of [termux/proot](https://github.com/termux/proot).
