mod bridge;
mod chip;
mod launcher;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // termux-usb runs this same program again, with the USB fd as argument
    let result = if std::env::var_os("TTYUSB_PORT_FILE").is_some() {
        bridge::run(&args)
    } else {
        launcher::run(args)
    };
    match result {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("ttyusb: {e}");
            std::process::exit(1);
        }
    }
}
