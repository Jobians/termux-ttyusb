use std::time::Duration;

use nusb::transfer::{ControlIn, ControlType, Recipient};
use nusb::{Interface, MaybeFuture};

use super::{vendor_out, Chip};
use crate::Result;

pub struct Ch340;

/// Prescaler/divisor register value for a baud rate
pub fn divisor(baud: u32) -> u16 {
    const CLOCK: u32 = 48_000_000;
    let div_of = |ps: u32, fact: u32| 1u32 << (12 - 3 * ps - fact);
    let ps = (0..4)
        .rev()
        .find(|&p| baud > CLOCK / (div_of(p, 1) * 512))
        .unwrap_or(0);
    let (mut fact, mut clk) = (1, div_of(ps, 1));
    let mut div = CLOCK / (clk * baud);
    if !(9..=255).contains(&div) {
        div /= 2;
        clk *= 2;
        fact = 0;
    }
    let rate = |d: u32| i64::from(16 * CLOCK / (clk * d));
    let want = 16 * i64::from(baud);
    if rate(div) - want >= want - rate(div + 1) {
        div += 1;
    }
    if fact == 1 && div % 2 == 0 {
        div /= 2;
        fact = 0;
    }
    ((0x100 - div) << 8 | fact << 2 | ps) as u16
}

impl Chip for Ch340 {
    fn endpoints(&self, _: &Interface) -> Result<(u8, u8, usize)> {
        Ok((0x82, 0x02, 32))
    }
    fn init(&self, usb: &Interface) -> Result<()> {
        vendor_out(usb, 0xA1, 0, 0)
    }
    fn set_baud(&self, usb: &Interface, baud: u32) -> Result<()> {
        // divisor() is only valid in this range
        if !(46..=3_000_000).contains(&baud) {
            return Err("unsupported baud rate".into());
        }
        vendor_out(usb, 0x9A, 0x1312, divisor(baud) | 0x80)?;
        vendor_out(usb, 0x9A, 0x2518, 0x00C3) // 8N1
    }
    fn set_lines(&self, usb: &Interface, dtr: bool, rts: bool) -> Result<()> {
        let bits = u16::from(dtr) * 0x20 | u16::from(rts) * 0x40;
        vendor_out(usb, 0xA4, !bits, 0)
    }
    /// As in Linux drivers/usb/serial/ch341.c
    fn set_break(&self, usb: &Interface, on: bool) -> Result<()> {
        const REGS: u16 = 0x1805; // line control and break registers
        let read = ControlIn {
            control_type: ControlType::Vendor,
            recipient: Recipient::Device,
            request: 0x95,
            value: REGS,
            index: 0,
            length: 2,
        };
        let data = usb.control_in(read, Duration::from_secs(1)).wait()?;
        let &[mut brk, mut lcr] = &data[..] else {
            return Err("cannot read break register".into());
        };
        if on {
            brk &= !0x01;
            lcr &= !0x40; // TX off
        } else {
            brk |= 0x01;
            lcr |= 0x40;
        }
        vendor_out(usb, 0x9A, REGS, u16::from_le_bytes([brk, lcr]))
    }
}
