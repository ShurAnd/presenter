pub fn safe_name(name: &str) -> String {
    let n: String = name
        .chars()
        .map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    let n = n.trim().trim_matches('.').to_string();
    if n.is_empty() { "file".into() } else { n }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_sanitizing_is_preserved() {
        assert_eq!(safe_name("../../report.pdf:stream"), "_.._report.pdf_stream");
        assert_eq!(safe_name("..."), "file");
        assert_eq!(safe_name("  deck.pptx  "), "deck.pptx");
        assert_eq!(safe_name("a/b\\c:d*e?f\"g<h>i|j"), "a_b_c_d_e_f_g_h_i_j");
    }
}
