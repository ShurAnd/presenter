use super::*;

#[test]
#[ignore = "requires real PowerPoint and explicit opt-in: PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
fn stage7_img_native_raster_export_and_cache() {
    let fixture_4_3 = preflight();
    let fixture_16_9 =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/3.0/pptx_5_slides.pptx");
    let output = std::env::var_os("PRESENTATOR_STAGE7_IMG_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::temp_dir().join(format!(
                "presentator_stage7_img_{}_{}",
                std::process::id(),
                now_ms()
            ))
        });
    std::fs::create_dir_all(&output).unwrap();
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| {
        let _ = tx.send((sid, event));
    });

    run_raster_native_case(
        &host,
        &rx,
        &fixture_16_9,
        4,
        5,
        (1920, 1080),
        &output.join("stage7_img_16x9.png"),
    );
    run_raster_native_case(
        &host,
        &rx,
        &fixture_4_3,
        2,
        3,
        (1440, 1080),
        &output.join("stage7_img_4x3.png"),
    );
    host.shutdown();
    println!("Stage 7.IMG.1 examples: {}", output.display());
}
