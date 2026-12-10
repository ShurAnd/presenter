use std::path::PathBuf;

pub(crate) fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "presentator_test_{tag}_{}",
        crate::network::net::unique_prefix()
    ));
    std::fs::create_dir_all(&dir).expect("временный каталог теста");
    dir
}
