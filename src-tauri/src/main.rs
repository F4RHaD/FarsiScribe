//! نقطهٔ ورود دسکتاپ FarsiScribe

// جلوگیری از یک هشدار ویندوز دربارهٔ اجرای برنامه بدون مانیفست
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    farsiscribe_lib::run()
}
