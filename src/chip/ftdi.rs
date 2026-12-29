//! FTDI FT232R. Requests and divisor follow Linux drivers/usb/serial/ftdi_sio.c

use nusb::Interface;

use super::{bulk_endpoints, vendor_out, Chip};
use crate::Result;

pub struct Ft232r;

const RESET: u8 = 0;
const SET_MODEM_CTRL: u8 = 1;
const SET_FLOW_CTRL: u8 = 2;
const SET_BAUD_RATE: u8 = 3;
const SET_DATA: u8 = 4;
const DATA_8N1: u16 = 0x0008;
const DATA_BREAK: u16 = 0x4000;

/// 14-bit integer divisor, with the fraction in eighths above it
pub fn divisor(baud: u32) -> u32 {
    const FRACTION: [u32; 8] = [0, 3, 2, 4, 1, 5, 6, 7];
    let eighths = (48_000_000 + baud) / (2 * baud); // rounded
    match eighths >> 3 | FRACTION[(eighths & 7) as usize] << 14 {
        1 => 0,      // 3 Mbaud
        0x4001 => 1, // 2 Mbaud
        other => other,
    }
}

impl Chip for Ft232r {
    /// Every IN packet starts with modem and line status
    fn status_bytes(&self) -> usize {
        2
    }
    fn endpoints(&self, usb: &Interface) -> Result<(u8, u8, usize)> {
        bulk_endpoints(usb)
    }
    fn init(&self, usb: &Interface) -> Result<()> {
        vendor_out(usb, RESET, 0, 0)?;
        vendor_out(usb, SET_FLOW_CTRL, 0, 0)
    }
    fn set_baud(&self, usb: &Interface, baud: u32) -> Result<()> {
        if !(184..=3_000_000).contains(&baud) {
            return Err("unsupported baud rate".into());
        }
        let value = divisor(baud);
        vendor_out(usb, SET_BAUD_RATE, value as u16, (value >> 16) as u16)?;
        vendor_out(usb, SET_DATA, DATA_8N1, 0)
    }
    fn set_lines(&self, usb: &Interface, dtr: bool, rts: bool) -> Result<()> {
        // low bits: line states; 0x0300: change both
        let value = 0x0300 | u16::from(dtr) | u16::from(rts) << 1;
        vendor_out(usb, SET_MODEM_CTRL, value, 0)
    }
    fn set_break(&self, usb: &Interface, on: bool) -> Result<()> {
        let value = if on { DATA_8N1 | DATA_BREAK } else { DATA_8N1 };
        vendor_out(usb, SET_DATA, value, 0)
    }
}
