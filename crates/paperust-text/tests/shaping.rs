//! Compares Arabic and Thai shaping with the C++ firmware (`just oracle text`).

use paperust_text::{arabic, thai};

fn testdata(path: &str) -> Vec<u8> {
    let full = format!("{}/../../testdata/{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&full).unwrap_or_else(|error| panic!("cannot read {full}: {error}"))
}

/// The cases and the C++ output, line by line.
fn cases_and(golden: &str) -> Vec<(Vec<u8>, String)> {
    let cases = testdata("text/shaping_cases.bin");
    let golden = String::from_utf8(testdata(&format!("golden/text/{golden}"))).unwrap();
    let cases: Vec<Vec<u8>> =
        cases.strip_suffix(b"\n").unwrap().split(|byte| *byte == b'\n').map(<[u8]>::to_vec).collect();
    let golden: Vec<String> = golden.lines().map(str::to_string).collect();
    assert_eq!(cases.len(), golden.len());
    cases.into_iter().zip(golden).collect()
}

#[test]
fn arabic_shaping_matches_cpp() {
    for (case, expected) in cases_and("arabic.txt") {
        let actual: Vec<String> = arabic::shape_text(&case).iter().map(|cp| format!("{cp:x}")).collect();
        assert_eq!(actual.join(" "), expected, "input {:?}", String::from_utf8_lossy(&case));
    }
}

#[test]
fn thai_clusters_match_cpp() {
    for (case, expected) in cases_and("thai.txt") {
        let clusters: Vec<String> = thai::build_clusters(&case)
            .iter()
            .map(|cluster| {
                let glyphs: Vec<String> = cluster
                    .iter()
                    .map(|glyph| {
                        format!(
                            "{:x}:{}:{}:{}",
                            glyph.codepoint,
                            glyph.x_offset,
                            glyph.y_offset,
                            u8::from(glyph.zero_advance)
                        )
                    })
                    .collect();
                glyphs.join(" ")
            })
            .collect();
        let mut actual = format!("{} #", clusters.join(" | "));
        let mut offset = 0;
        while offset < case.len() {
            let next = thai::next_cluster_boundary(&case, offset);
            actual.push_str(&format!(" {next}"));
            offset = if next > offset { next } else { offset + 1 };
        }
        assert_eq!(actual, expected, "input {:?}", String::from_utf8_lossy(&case));
    }
}
