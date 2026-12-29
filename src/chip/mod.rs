mod cdc;
pub mod ch340;
mod cp210x;
pub mod ftdi;

use std::sync::Arc;
use std::time::Duration;

use nusb::descriptors::TransferType;
use nusb::transfer::{ControlOut, ControlType, Recipient};
use nusb::{Device, Interface, MaybeFuture};

use crate::Result;

/// What each adapter chip must provide
pub trait Chip: Send + Sync {
    /// Returns (control interface, data interface)
    fn interfaces(&self) -> (u8, u8) {
        (0, 0)
    }
    /// Bytes to drop from the start of every IN packet
    fn status_bytes(&self) -> usize {
        0
    }
    /// Returns (IN address, OUT address, IN packet size)
    fn endpoints(&self, usb: &Interface) -> Result<(u8, u8, usize)>;
    fn init(&self, usb: &Interface) -> Result<()>;
    fn set_baud(&self, usb: &Interface, baud: u32) -> Result<()>;
    fn set_lines(&self, usb: &Interface, dtr: bool, rts: bool) -> Result<()>;
    fn set_break(&self, usb: &Interface, on: bool) -> Result<()>;
}

pub fn detect(device: &Device) -> Result<Arc<dyn Chip>> {
    let desc = device.device_descriptor();
    match (desc.vendor_id(), desc.product_id()) {
        (0x1a86, 0x7523) => Ok(Arc::new(ch340::Ch340)),
        (0x10c4, 0xea60) => Ok(Arc::new(cp210x::Cp210x)),
        (0x0403, 0x6001) => Ok(Arc::new(ftdi::Ft232r)),
        // anything else is supported if it is a standard serial device
        (vendor, product) => match cdc::CdcAcm::find(device) {
            Some(cdc) => Ok(Arc::new(cdc)),
            None => Err(format!("unsupported adapter {vendor:04x}:{product:04x}").into()),
        },
    }
}

/// Reads the bulk endpoints from the interface descriptor
fn bulk_endpoints(usb: &Interface) -> Result<(u8, u8, usize)> {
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
