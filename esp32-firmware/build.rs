fn main() {
    for name in [
        "FIRMWARE_MODE",
        "WIFI_SSID",
        "WIFI_PASS",
        "WIFI_SSID_2",
        "WIFI_PASS_2",
        "BACKEND_URL",
        "DEVICE_TOKEN",
        "INTERCOM_NUMBER",
        "TABLE_LINK",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    embuild::espidf::sysenv::output();
}
