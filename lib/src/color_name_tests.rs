//! Color-name constraints. Name-free optimizes must match the 0.18.1 palettes.
use super::color_names::{self, STATUS_CONFLICT, STATUS_MET, STATUS_UNKNOWN};
use super::*;

const HUES: [&str; 9] = [
    "red", "orange", "yellow", "green", "cyan", "blue", "purple", "magenta", "pink",
];

fn hex_palette(srgb: &[f32]) -> String {
    srgb.chunks(3)
        .map(|c| {
            format!(
                "#{:02x}{:02x}{:02x}",
                (c[0] * 255.0).round() as u8,
                (c[1] * 255.0).round() as u8,
                (c[2] * 255.0).round() as u8,
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn seed_a(n: usize) -> Vec<u16> {
    let a = [
        0u16, 0, 255, 255, 0, 0, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255, 0, 255,
    ];
    a[..n * 3].to_vec()
}

fn seed_b(n: usize) -> Vec<u16> {
    let b = [
        255u16, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0, 0, 255, 255, 255, 0, 255,
    ];
    b[..n * 3].to_vec()
}

fn limits(n: usize) -> Vec<u16> {
    (0..n).flat_map(|_| [0u16, 65535]).collect()
}

fn run(colors: &[u16], locked: &[u16], names: &[&str], lum: [u16; 2]) -> OptimizeStatusResult {
    optimize_with_status(
        colors,
        locked,
        &[],
        &limits(colors.len() / 3),
        &lum,
        vec![],
        names.iter().map(|s| (*s).to_string()).collect(),
        Some(2700),
        Some(32),
        Some(false),
        Some(18),
    )
}

fn assert_met(result: &OptimizeStatusResult, channel: usize, name: &str, what: &str) {
    assert_eq!(
        result.name_status[channel], STATUS_MET,
        "{}: status {} reads {}",
        what, result.name_status[channel], result.reads_as[channel]
    );
    assert_eq!(
        result.reads_as[channel], name,
        "{}: reads as {}",
        what, result.reads_as[channel]
    );
    let base = channel * 3;
    let bytes = [0, 1, 2].map(|k| (result.srgb_linear[base + k] * 255.0).round() as u8);
    for k in 0..3 {
        let exact = bytes[k] as f32 / 255.0;
        assert!(
            (result.srgb_linear[base + k] - exact).abs() < 1e-6,
            "{}: channel is not an 8-bit color",
            what
        );
    }
    let named = name_color(bytes[0] as f64, bytes[1] as f64, bytes[2] as f64);
    assert_eq!(named.term, name, "{}: bytes read {}", what, named.term);
}

#[test]
fn normalizes_and_lists_color_names() {
    assert_eq!(color_names::normalize_color_name("Red"), "red");
    assert_eq!(color_names::normalize_color_name("light blue"), "lightblue");
    assert_eq!(color_names::normalize_color_name("Light-Blue"), "lightblue");
    assert_eq!(color_names::normalize_color_name("  "), "");
    let names = color_names();
    assert_eq!(names.len(), 153);
    assert!(names.iter().any(|n| n == "red"));
    assert!(names.iter().any(|n| n == "lightblue"));
    assert_eq!(names.iter().filter(|n| n.as_str() == "red").count(), 1);
}

#[test]
fn name_color_reads_primary_red() {
    let named = name_color(255.0, 0.0, 0.0);
    assert_eq!(named.term, "red");
    assert!(named.probability > 0.2, "{}", named.probability);
}

#[test]
fn basic_hues_are_placeable() {
    let missing: Vec<&str> = HUES
        .iter()
        .copied()
        .filter(|name| !color_names::term_feasible(name, 0.0, 1.0))
        .collect();
    assert!(
        missing.is_empty(),
        "no in-band swatch for {}",
        missing.join(", ")
    );
}

#[test]
fn name_free_palettes_match_0_18_1() {
    let cases = [
        (6usize, "#ff0022 #ff00ff #00f4ff #002cff #ffc000 #00ff00"),
        (4, "#00ff00 #00acff #ff00ff #ff8600"),
        (3, "#ff0000 #007bff #00ff00"),
    ];
    for (n, golden) in cases {
        let names = vec![""; n];
        let out = run(&seed_a(n), &vec![0u16; n], &names, [60, 92]);
        assert_eq!(hex_palette(&out.srgb_linear), golden, "{}ch name-free", n);
        assert!(out.name_status.iter().all(|s| s.is_empty()));
    }
}

#[test]
fn named_channels_read_as_requested() {
    let n = 6usize;
    let locked = vec![0u16; n];
    let seeds: [(&str, Vec<u16>); 3] = [
        ("A", seed_a(n)),
        ("B", seed_b(n)),
        ("grey", vec![128u16; n * 3]),
    ];
    for name in HUES {
        for channel in 0..n {
            let mut names = vec![""; n];
            names[channel] = name;
            for (seed_name, seed) in &seeds {
                let out = run(seed, &locked, &names, [60, 92]);
                assert_met(
                    &out,
                    channel,
                    name,
                    &format!("{name} @ {channel} seed {seed_name}"),
                );
            }
        }
    }

    let six = ["red", "green", "blue", "yellow", "magenta", "cyan"];
    let out = run(&seed_a(n), &locked, &six, [60, 92]);
    for (i, name) in six.iter().enumerate() {
        assert_met(&out, i, name, "all six");
    }

    let ypo = ["yellow", "purple", "", "", "", "orange"];
    let out = run(&seed_a(n), &locked, &ypo, [60, 92]);
    assert_met(&out, 0, "yellow", "ypo yellow");
    assert_eq!(out.name_status[2], "");
    assert_met(&out, 1, "purple", "ypo purple");
    assert_met(&out, 5, "orange", "ypo orange");

    let three = run(
        &seed_a(3),
        &vec![0u16; 3],
        &["yellow", "purple", ""],
        [60, 92],
    );
    assert_met(&three, 0, "yellow", "3ch yellow");
    assert_met(&three, 1, "purple", "3ch purple");
    assert_eq!(three.name_status[2], "");

    let mut locked_mid = vec![0u16; n];
    locked_mid[2] = 1;
    let named = ["red", "green", "", "yellow", "magenta", "cyan"];
    let out = run(&seed_a(n), &locked_mid, &named, [60, 92]);
    let pinned = seed_a(n);
    for k in 0..3 {
        let got = out.srgb_linear[6 + k];
        let want = pinned[6 + k] as f32 / 255.0;
        assert!(
            (got - want).abs() < 1e-6,
            "locked channel moved: {} vs {}",
            got,
            want
        );
    }
    for (i, name) in named.iter().enumerate() {
        if name.is_empty() {
            assert_eq!(out.name_status[i], "");
        } else {
            assert_met(&out, i, name, "locked-neighbor");
        }
    }

    let fancy = run(
        &seed_a(4),
        &vec![0u16; 4],
        &["Red", "light blue", "", ""],
        [60, 92],
    );
    let plain = run(
        &seed_a(4),
        &vec![0u16; 4],
        &["red", "lightblue", "", ""],
        [60, 92],
    );
    assert_eq!(
        hex_palette(&fancy.srgb_linear),
        hex_palette(&plain.srgb_linear)
    );
    assert_met(&fancy, 0, "red", "Red");
    assert_met(&fancy, 1, "lightblue", "light blue");

    let unknown = run(
        &seed_a(n),
        &locked,
        &["notacolor", "", "", "", "", ""],
        [60, 92],
    );
    let unnamed = run(&seed_a(n), &locked, &vec![""; n], [60, 92]);
    assert_eq!(unknown.name_status[0], STATUS_UNKNOWN);
    assert_eq!(
        hex_palette(&unknown.srgb_linear),
        hex_palette(&unnamed.srgb_linear)
    );

    // Named channels may leave the band, so white and brown are met even when the
    // caller's window does not contain them.
    let white_lo = run(&seed_a(4), &vec![0u16; 4], &["white", "", "", ""], [60, 92]);
    assert_met(&white_lo, 0, "white", "white L60-92");
    let white_hi = run(
        &seed_a(4),
        &vec![0u16; 4],
        &["white", "", "", ""],
        [60, 100],
    );
    assert_met(&white_hi, 0, "white", "white L60-100");
    let brown_hi = run(&seed_a(4), &vec![0u16; 4], &["brown", "", "", ""], [60, 92]);
    assert_met(&brown_hi, 0, "brown", "brown L60-92");
    let brown_lo = run(&seed_a(4), &vec![0u16; 4], &["brown", "", "", ""], [30, 92]);
    assert_met(&brown_lo, 0, "brown", "brown L30-92");

    let reds = run(
        &seed_a(4),
        &vec![0u16; 4],
        &["red", "red", "", ""],
        [60, 92],
    );
    for i in 0..2 {
        assert!(
            reds.name_status[i] == STATUS_MET || reds.name_status[i] == STATUS_CONFLICT,
            "red,{} status {}",
            i,
            reds.name_status[i]
        );
        if reds.name_status[i] == STATUS_MET {
            assert_eq!(reds.reads_as[i], "red");
        }
    }
    assert_eq!(reds.name_status[0], STATUS_MET, "first red should be met");
    assert_met(&reds, 0, "red", "first red bytes");
}

const REACHABLE: [&str; 33] = [
    "green",
    "blue",
    "purple",
    "red",
    "pink",
    "yellow",
    "orange",
    "brown",
    "teal",
    "lightblue",
    "grey",
    "limegreen",
    "magenta",
    "lightgreen",
    "cyan",
    "darkgreen",
    "olive",
    "navyblue",
    "lavender",
    "black",
    "tan",
    "yellowgreen",
    "maroon",
    "darkpurple",
    "salmon",
    "peach",
    "beige",
    "mustard",
    "mauve",
    "lightpink",
    "darkteal",
    "white",
    "offwhite",
];

#[test]
fn reachable_names_are_the_byte_argmaxes() {
    let got: std::collections::HashSet<String> =
        color_names::reachable_color_names().into_iter().collect();
    let missing: Vec<&str> = REACHABLE
        .iter()
        .copied()
        .filter(|n| !got.contains(*n))
        .collect();
    assert!(
        missing.is_empty(),
        "missing reachable names: {}",
        missing.join(", ")
    );
    for name in [
        "hotpink",
        "skyblue",
        "turquoise",
        "violet",
        "gold",
        "coral",
        "crimson",
    ] {
        assert!(!got.contains(name), "{} should be unreachable", name);
    }
    assert_eq!(got.len(), REACHABLE.len());
}

#[test]
fn met_names_survive_byte_rounding() {
    let seed = vec![
        0u16, 0, 255, 255, 255, 255, 255, 0, 0, 0, 255, 0, 255, 255, 0,
    ];
    let out = run(
        &seed,
        &vec![0u16; 5],
        &["blue", "teal", "red", "mustard", "red"],
        [60, 92],
    );
    assert_met(&out, 0, "blue", "repro blue");
    assert_met(&out, 1, "teal", "repro teal");
    assert_met(&out, 2, "red", "repro red");
    assert_met(&out, 3, "mustard", "repro mustard");
    assert_met(&out, 4, "red", "repro second red");

    let six = run(
        &seed_a(6),
        &vec![0u16; 6],
        &["red", "green", "blue", "yellow", "magenta", "cyan"],
        [60, 92],
    );
    for (i, name) in ["red", "green", "blue", "yellow", "magenta", "cyan"]
        .iter()
        .enumerate()
    {
        assert_met(&six, i, name, "repro six");
    }

    let white = run(
        &seed_a(4),
        &vec![0u16; 4],
        &["white", "", "", ""],
        [60, 100],
    );
    assert_met(&white, 0, "white", "repro white");

    let hot = run(&seed_a(3), &vec![0u16; 3], &["hot pink", "", ""], [60, 92]);
    assert_eq!(hot.name_status[0], color_names::STATUS_INFEASIBLE);
}
