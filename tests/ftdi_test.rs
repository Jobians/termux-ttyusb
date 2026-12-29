//! Baud rate math of the FTDI driver

use ttyusb::chip::ftdi::divisor;

/// Baud rate the chip would produce from the divisor
fn actual(value: u32) -> f64 {
    match value {
        0 => 3_000_000.0,
        1 => 2_000_000.0,
        _ => {
            // fraction code -> eighths
            const EIGHTHS: [u32; 8] = [0, 4, 2, 1, 3, 5, 6, 7];
            let eighths = EIGHTHS[(value >> 14) as usize];
            3_000_000.0 / (f64::from(value & 0x3FFF) + f64::from(eighths) / 8.0)
        }
    }
}

/// From FTDI application note AN232B-05
#[test]
fn known_values() {
    for (baud, value) in [
        (9600, 0x4138),
        (19_200, 0x809C),
        (38_400, 0xC04E),
        (57_600, 0xC034),
        (115_200, 0x001A),
        (230_400, 0x000D),
        (460_800, 0x4006),
        (921_600, 0x8003),
    ] {
        assert_eq!(divisor(baud), value, "{baud}");
    }
}

/// 2500000 is left out: it needs a divisor between 1 and 2,
/// where the chip allows no fraction
#[test]
fn common_rates_within_one_percent() {
    for baud in [
        300, 600, 1200, 1800, 2400, 4800, 9600, 19_200, 38_400, 57_600, 74_880,
        115_200, 230_400, 250_000, 460_800, 500_000, 576_000, 921_600,
        1_000_000, 1_152_000, 1_500_000, 2_000_000, 3_000_000,
    ] {
        let error = (actual(divisor(baud)) / f64::from(baud) - 1.0).abs();
        assert!(error < 0.01, "{baud}: {error}");
    }
}
