fn main() {
    for name in [
        "FIRMWARE_MODE",
        "WIFI_SSID",
        "WIFI_PASS",
        "BACKEND_URL",
        "DEVICE_TOKEN",
        "INTERCOM_NUMBER",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    embuild::espidf::sysenv::output();
}
