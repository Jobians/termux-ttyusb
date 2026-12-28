//! Silicon Labs CP210x, single-port parts (CP2102, CP2102N, CP2104).
//! Request numbers follow Linux drivers/usb/serial/cp210x.c and AN571.

use std::time::Duration;

use nusb::descriptors::TransferType;
use nusb::transfer::{ControlOut, ControlType, Recipient};
use nusb::{Interface, MaybeFuture};

use super::Chip;
use crate::Result;

pub struct Cp210x;

const IFC_ENABLE: u8 = 0x00;
const SET_LINE_CTL: u8 = 0x03;
const SET_BREAK: u8 = 0x05;
const SET_MHS: u8 = 0x07;
const SET_BAUDRATE: u8 = 0x1E;

fn send(usb: &Interface, request: u8, value: u16, data: &[u8]) -> Result<()> {
    let transfer = ControlOut {
        control_type: ControlType::Vendor,
        recipient: Recipient::Interface,
        request,
        value,
        index: 0, // interface number
        data,
    };
    usb.control_out(transfer, Duration::from_secs(1)).wait()?;
    Ok(())
}

impl Chip for Cp210x {
    /// Addresses differ between models, so read them from the device
    fn endpoints(&self, usb: &Interface) -> Result<(u8, u8, usize)> {
        let desc = usb.descriptors().next().ok_or("no interface descriptor")?;
        let (mut input, mut output) = (None, None);
        for e in desc.endpoints() {
            if e.transfer_type() != TransferType::Bulk {
                continue;
            }
            if e.address() & 0x80 != 0 {
                input = Some((e.address(), e.max_packet_size()));
            } else {
                output = Some(e.address());
            }
        }
        let (input, size) = input.ok_or("no bulk IN endpoint")?;
        Ok((input, output.ok_or("no bulk OUT endpoint")?, size))
    }
    fn init(&self, usb: &Interface) -> Result<()> {
        send(usb, IFC_ENABLE, 1, &[])
    }
    fn set_baud(&self, usb: &Interface, baud: u32) -> Result<()> {
        send(usb, SET_BAUDRATE, 0, &baud.to_le_bytes())?;
        send(usb, SET_LINE_CTL, 0x0800, &[]) // 8N1
    }
    fn set_lines(&self, usb: &Interface, dtr: bool, rts: bool) -> Result<()> {
        // low bits: line states; 0x0300: change both
        let value = 0x0300 | u16::from(dtr) | u16::from(rts) << 1;
        send(usb, SET_MHS, value, &[])
    }
    fn set_break(&self, usb: &Interface, on: bool) -> Result<()> {
        send(usb, SET_BREAK, u16::from(on), &[])
    }
}
