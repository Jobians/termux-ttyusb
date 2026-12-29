//! Baud rate math of the CH340 driver

use ttyusb::chip::ch340::divisor;

/// Baud rate the chip would produce from the register value
fn actual(value: u16) -> f64 {
    let (ps, fact) = (u32::from(value & 3), u32::from(value >> 2 & 1));
    let div = 256 - u32::from(value >> 8);
    48_000_000.0 / f64::from((1u32 << (12 - 3 * ps - fact)) * div)
}

fn error(baud: u32) -> f64 {
    (actual(divisor(baud)) / f64::from(baud) - 1.0).abs()
}

#[test]
fn known_values() {
    assert_eq!(divisor(9600), 0xB202);
    assert_eq!(divisor(115_200), 0xCC03);
}

#[test]
fn common_rates_within_one_percent() {
    for baud in [
        300, 600, 1200, 1800, 2400, 4800, 9600, 19_200, 38_400, 57_600, 74_880,
        115_200, 230_400, 250_000, 460_800, 500_000, 576_000, 921_600,
        1_000_000, 1_500_000, 2_000_000, 3_000_000,
    ] {
        assert!(error(baud) < 0.01, "{baud}: {}", error(baud));
    }
}

/// The closest the chip can get is 1.2 Mbaud
#[test]
fn rate_1152000_within_five_percent() {
    assert!(error(1_152_000) < 0.05);
}

/// Debug builds panic on overflow
#[test]
fn whole_accepted_range() {
    for baud in 46..=3_000_000 {
        divisor(baud);
    }
}
