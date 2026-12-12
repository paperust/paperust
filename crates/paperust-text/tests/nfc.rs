//! Compares NFC normalisation with the C++ firmware (`just oracle text`).

use paperust_text::normalize_nfc;

fn testdata(path: &str) -> Vec<u8> {
    let full = format!("{}/../../testdata/{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&full).unwrap_or_else(|error| panic!("cannot read {full}: {error}"))
}

#[test]
fn normalisation_matches_cpp() {
    let cases = testdata("text/nfc_cases.bin");
    let golden = String::from_utf8(testdata("golden/text/nfc.txt")).unwrap();
    let cases: Vec<&[u8]> = cases.strip_suffix(b"\n").unwrap().split(|byte| *byte == b'\n').collect();
    let golden: Vec<&str> = golden.lines().collect();
    assert_eq!(cases.len(), golden.len());
    for (case, expected) in cases.iter().zip(golden) {
        let mut text = case.to_vec();
        normalize_nfc(&mut text);
        let actual: String = text.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(actual, expected, "input {:?}", String::from_utf8_lossy(case));
    }
}
