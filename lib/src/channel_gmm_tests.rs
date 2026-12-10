use super::{channel_gmm, channel_gmm_with_status, channel_gmm_with_status_rng, subsample_channel};
use rand::rngs::StdRng;
use rand::SeedableRng;

fn separable() -> Vec<u16> {
    let mut v = Vec::with_capacity(180);
    for i in 0..60u16 {
        v.push(30 + (i % 5));
        v.push(800 + (i % 7) * 10);
        v.push(12000 + (i % 9) * 30);
    }
    v
}

fn two_levels() -> Vec<u16> {
    (0..32).map(|i| if i % 2 == 0 { 40 } else { 900 }).collect()
}

#[test]
fn ok_status_matches_channel_gmm() {
    let data = separable();
    let fitted = channel_gmm(&data, None, None, None, None);
    let report = channel_gmm_with_status(&[&data], None, None, None, None);
    assert_eq!(
        report.status,
        vec!["ok".to_string()],
        "limits {:?}",
        report.limits
    );
    assert_eq!(report.limits, fitted);
    assert_eq!(fitted.len(), 2);
}

#[test]
fn fallback_minmax_is_subsampled_not_full_or_domain() {
    let mut raw = vec![1000u16; 300];
    raw[0] = 7;
    raw[1] = 52000;
    let n = 12u32;
    let mut found = None;
    for seed in 1..40 {
        let mut rng = StdRng::seed_from_u64(seed);
        let sampled = subsample_channel(&raw, n as usize, &mut rng);
        let lo = sampled.iter().copied().min().unwrap();
        let hi = sampled.iter().copied().max().unwrap();
        if lo != 7 || hi != 52000 {
            found = Some((seed, lo, hi, sampled.len()));
            break;
        }
    }
    let (seed, lo, hi, sampled_len) = found.expect("subsample kept both raw extremes");
    assert!(sampled_len < raw.len());
    let mut rng = StdRng::seed_from_u64(seed);
    let report =
        channel_gmm_with_status_rng(&[&raw], Some(n), Some(1e-6), Some(20), Some(1), &mut rng);
    assert_eq!(report.status, vec!["fallback-minmax".to_string()]);
    assert_eq!(report.limits, vec![lo as f32, hi as f32]);
    assert_ne!(report.limits, vec![7.0, 52000.0]);
    assert_ne!(report.limits, vec![0.0, 65535.0]);
    assert!(channel_gmm(&raw, Some(n), Some(1e-6), Some(20), Some(1)).is_empty());

    let public = channel_gmm_with_status(&[&raw], Some(n), Some(1e-6), Some(20), Some(1));
    assert_eq!(public.status, vec!["fallback-minmax".to_string()]);
    assert_eq!(public.limits.len(), 2);
    assert_ne!(public.limits, vec![0.0, 65535.0]);
    for v in &public.limits {
        assert!(
            v.is_finite() && raw.contains(&(*v as u16)),
            "limit {v} is not in the subsampled channel"
        );
    }
}

#[test]
fn empty_channel_keeps_empty_limits() {
    let report = channel_gmm_with_status(&[&[]], None, None, None, None);
    assert_eq!(report.status, vec!["empty".to_string()]);
    assert!(report.limits.is_empty());
    assert_ne!(report.limits, vec![0.0, 65535.0]);
    assert!(channel_gmm(&[], None, None, None, None).is_empty());
}

#[test]
fn mixed_call_one_ok_one_fallback() {
    let ok = separable();
    let bad = two_levels();
    let report = channel_gmm_with_status(&[&ok, &bad], None, None, None, None);
    assert_eq!(
        report.status,
        vec!["ok".to_string(), "fallback-minmax".to_string()]
    );
    let fitted = channel_gmm(&ok, None, None, None, None);
    assert_eq!(report.limits.len(), 4);
    assert_eq!(&report.limits[..2], fitted.as_slice());
    assert_eq!(&report.limits[2..], &[40.0, 900.0]);
    assert!(channel_gmm(&bad, None, None, None, None).is_empty());
}
