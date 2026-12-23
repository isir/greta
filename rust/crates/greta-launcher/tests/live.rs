//! greta-launcher's readiness check against a running Greta. Ignored by default (CI has no Greta); run with
//!     rust/target/debug/greta-launcher --wait minimal-headless-activemq      (GRETA_TTS_REPLAY=tests/tts, JDK 8)
//!     cargo test -p greta-launcher --test live -- --ignored

use std::path::PathBuf;
use std::time::Duration;

use greta_launcher::ready::{Readiness, wait_ready};

#[tokio::test]
#[ignore = "needs Greta running minimal-headless-activemq"]
async fn a_running_greta_is_ready() {
    let fml = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fml/01-salutation.xml"),
    )
    .unwrap();
    let mut check = Readiness::new("localhost:61613", &fml);
    check.timeout = Duration::from_secs(120);
    let took = wait_ready(&check).await.expect("Greta not ready");
    assert!(took < Duration::from_secs(120));
}
