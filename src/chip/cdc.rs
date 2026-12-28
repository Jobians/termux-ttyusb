//! USB CDC-ACM: native USB boards, CH343 and CH9102.
//! Requests follow Linux drivers/usb/class/cdc-acm.c.

use std::time::Duration;

use nusb::transfer::{ControlOut, ControlType, Recipient};
use nusb::{Device, Interface, MaybeFuture};

use super::{bulk_endpoints, Chip};
use crate::Result;

const SET_LINE_CODING: u8 = 0x20;
const SET_CONTROL_LINE_STATE: u8 = 0x22;
const SEND_BREAK: u8 = 0x23;

pub struct CdcAcm {
    control: u8,
    data: u8,
}

impl CdcAcm {
    /// The first serial port of the device, if it has one
    pub fn find(device: &Device) -> Option<Self> {
        let config = device.active_configuration().ok()?;
        let control = config
            .interface_alt_settings()
            .find(|i| i.class() == 0x02 && i.subclass() == 0x02)?
            .interface_number();
        let data = config
            .interface_alt_settings()
            .find(|i| i.class() == 0x0A && i.interface_number() > control)?
            .interface_number();
        Some(Self { control, data })
    }

    fn send(&self, usb: &Interface, request: u8, value: u16, data: &[u8]) -> Result<()> {
        let transfer = ControlOut {
            control_type: ControlType::Class,
            recipient: Recipient::Interface,
            request,
            value,
            index: u16::from(self.control),
            data,
        };
        usb.control_out(transfer, Duration::from_secs(1)).wait()?;
        Ok(())
    }
}

impl Chip for CdcAcm {
    fn interfaces(&self) -> (u8, u8) {
        (self.control, self.data)
    }
    /// Takes the data interface
    fn endpoints(&self, usb: &Interface) -> Result<(u8, u8, usize)> {
        bulk_endpoints(usb)
    }
    fn init(&self, _: &Interface) -> Result<()> {
        Ok(())
    }
    fn set_baud(&self, usb: &Interface, baud: u32) -> Result<()> {
        let mut coding = [0, 0, 0, 0, 0, 0, 8]; // 8N1
        coding[..4].copy_from_slice(&baud.to_le_bytes());
        self.send(usb, SET_LINE_CODING, 0, &coding)
    }
    fn set_lines(&self, usb: &Interface, dtr: bool, rts: bool) -> Result<()> {
        let value = u16::from(dtr) | u16::from(rts) << 1;
        self.send(usb, SET_CONTROL_LINE_STATE, value, &[])
    }
    fn set_break(&self, usb: &Interface, on: bool) -> Result<()> {
        // 0xFFFF: until turned off
        self.send(usb, SEND_BREAK, if on { 0xFFFF } else { 0 }, &[])
    }
}
