use glyph::core::image_decode::{decode_dib_to_rgba, make_thumbnail, MAX_IMAGE_DIM};
use glyph::core::notification::NotificationManager;

#[test]
fn notification_latest_action_wins_and_cancels_stale_timers() {
    let mut nm = NotificationManager::new();

    // Copy A -> schedules timer g1
    let g1 = nm.show("Copied: item A", false, false);
    assert_eq!(nm.current().unwrap().message, "Copied: item A");

    // Immediately Copy B -> schedules timer g2 (supersedes g1)
    let g2 = nm.show("Copied: item B", false, false);
    assert_ne!(g1, g2);
    assert_eq!(nm.current().unwrap().message, "Copied: item B");

    // Stale timer g1 fires -> MUST be ignored!
    assert!(!nm.expire(g1));
    assert_eq!(nm.current().unwrap().message, "Copied: item B");

    // Repeating same item resets generation.
    let g3 = nm.show("Copied: item B", false, false);
    assert!(!nm.expire(g2));
    assert!(nm.expire(g3));
    assert!(nm.current().is_none());
}

#[test]
fn dib_decoder_decodes_real_24bit_and_rejects_malformed() {
    // Build a valid 2x2 24-bit BI_RGB bottom-up DIB.
    let mut dib = vec![0u8; 40 + 2 * 8]; // 4-byte aligned stride for 2*3=6 -> 8 bytes/row
    dib[0..4].copy_from_slice(&40u32.to_le_bytes()); // biSize
    dib[4..8].copy_from_slice(&2i32.to_le_bytes());  // width = 2
    dib[8..12].copy_from_slice(&2i32.to_le_bytes()); // height = 2 (bottom-up)
    dib[12..14].copy_from_slice(&1u16.to_le_bytes());// planes = 1
    dib[14..16].copy_from_slice(&24u16.to_le_bytes());// bpp = 24
    // Bottom row (y=1): pure Blue (B=255,G=0,R=0) at x=0, pure Green at x=1
    dib[40..43].copy_from_slice(&[255, 0, 0]);
    dib[43..46].copy_from_slice(&[0, 255, 0]);
    // Top row (y=0): pure Red (B=0,G=0,R=255) at x=0, pure White at x=1
    dib[48..51].copy_from_slice(&[0, 0, 255]);
    dib[51..54].copy_from_slice(&[255, 255, 255]);

    let decoded = decode_dib_to_rgba(&dib).expect("decode 2x2 DIB");
    assert_eq!(decoded.width, 2);
    assert_eq!(decoded.height, 2);
    // Top-left pixel (x=0, y=0) must be Red (R=255, G=0, B=0, A=255).
    assert_eq!(&decoded.rgba[0..4], &[255, 0, 0, 255]);
    // Bottom-left pixel (x=0, y=1) must be Blue.
    assert_eq!(&decoded.rgba[8..12], &[0, 0, 255, 255]);

    // Thumbnail downscale works cleanly.
    let thumb = make_thumbnail(&decoded, 1);
    assert_eq!(thumb.width, 1);
    assert_eq!(thumb.height, 1);

    // Reject truncated and oversized DIBs.
    assert!(decode_dib_to_rgba(&[0u8; 10]).is_err());
    let mut huge = dib.clone();
    huge[4..8].copy_from_slice(&((MAX_IMAGE_DIM + 1) as i32).to_le_bytes());
    assert!(decode_dib_to_rgba(&huge).is_err());
}
