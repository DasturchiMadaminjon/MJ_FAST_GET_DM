// Windows'da release rejimida qo'shimcha konsol oynasi ochilmasin
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    mjfg_app::run();
}
