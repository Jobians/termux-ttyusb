mod ch340;
mod cp210x;

use std::sync::Arc;
use std::time::Duration;

use nusb::transfer::{ControlOut, ControlType, Recipient};
use nusb::{Interface, MaybeFuture};

use crate::Result;

/// What each adapter chip must provide
pub trait Chip: Send + Sync {
    /// Returns (IN address, OUT address, IN packet size)
    fn endpoints(&self, usb: &Interface) -> Result<(u8, u8, usize)>;
    fn init(&self, usb: &Interface) -> Result<()>;
    fn set_baud(&self, usb: &Interface, baud: u32) -> Result<()>;
    fn set_lines(&self, usb: &Interface, dtr: bool, rts: bool) -> Result<()>;
    fn set_break(&self, usb: &Interface, on: bool) -> Result<()>;
}

pub fn detect(vendor: u16, product: u16) -> Result<Arc<dyn Chip>> {
    match (vendor, product) {
        (0x1a86, 0x7523) => Ok(Arc::new(ch340::Ch340)),
        (0x10c4, 0xea60) => Ok(Arc::new(cp210x::Cp210x)),
        _ => Err(format!("unsupported adapter {vendor:04x}:{product:04x}").into()),
    }
}

fn vendor_out(usb: &Interface, request: u8, value: u16, index: u16) -> Result<()> {
    let transfer = ControlOut {
        control_type: ControlType::Vendor,
        recipient: Recipient::Device,
        request,
        value,
        index,
        data: &[],
    };
    usb.control_out(transfer, Duration::from_secs(1)).wait()?;
    Ok(())
}
