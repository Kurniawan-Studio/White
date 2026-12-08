use focusforge_core::sync;

/// Golden vector — the exact same verifier/nonce pair is asserted in the JS
/// test (test/api.test.js), so the Rust client and the browser client can
/// never drift apart. Generated with Node's crypto (reference implementation).
const VERIFIER: &str = "argon2id$v=19$m=65536,t=3,p=4$c29tZXNhbHQ$0123456789abcdef0123456789abcdef";
const NONCE: &str = "00112233445566778899aabbccddeeff";
const MAC: &str = "0bb85fbac500505ea9d7cd7331062b2689a0521ecf812d0b6bcc4d47eafd4e30";

#[test]
fn proof_mac_matches_golden_vector() {
    assert_eq!(sync::proof_mac(VERIFIER, NONCE), MAC);
}

#[test]
fn proof_mac_changes_with_nonce() {
    assert_ne!(sync::proof_mac(VERIFIER, NONCE), sync::proof_mac(VERIFIER, "other"));
    assert_ne!(sync::proof_mac(VERIFIER, NONCE), sync::proof_mac("other", NONCE));
}
