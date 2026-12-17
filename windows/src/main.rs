#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod net;
#[cfg(windows)]
mod win;

fn main() {
    #[cfg(windows)]
    win::run();
}
