// Скрываем консольное окно в release-сборке.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    arz_launcher_lib::run();
}
