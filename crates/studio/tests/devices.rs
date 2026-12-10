#[test]
fn listing_devices_does_not_require_prior_init() {
    let _ = studio::list_devices();
}
