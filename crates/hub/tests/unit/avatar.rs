use super::{content_id, default_png, default_v2_png};

#[test]
fn monsters_are_stable_bounded_distinct_and_preserve_the_old_renderer() {
    let id = "11111111-1111-4111-8111-111111111111";
    let png = default_v2_png(id).unwrap();
    assert_eq!(png, default_v2_png(id).unwrap());
    assert_ne!(png, default_png(id).unwrap());
    let image = image::load_from_memory(&png).unwrap();
    assert_eq!((image.width(), image.height()), (256, 256));
    assert!(png.len() < 16 * 1024);
    let variants: std::collections::HashSet<_> = (1..=64)
        .map(|index| {
            content_id(&default_v2_png(&format!("00000000-0000-4000-8000-{index:012x}")).unwrap())
        })
        .collect();
    assert_eq!(variants.len(), 64);
}
