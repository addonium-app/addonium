// Prevents an extra console window on Windows in release builds (kept for the later port).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    addonium_lib::run();
}
