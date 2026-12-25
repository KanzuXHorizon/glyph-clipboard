use glyph::core::domain::{FormatKind, FormatVariantInput, SemanticKind, SourceApp};
use glyph::core::search::SearchQuery;
use glyph::storage::crypto::KeyRing;
use glyph::storage::GlyphStore;
use std::mem::size_of;
use std::time::Instant;
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::GetCurrentProcess;

fn mem_mib() -> (f64, f64) {
    let mut pmc = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    let ok = unsafe {
        K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut pmc as *mut _ as *mut _,
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )
    };
    if ok.as_bool() {
        (
            pmc.WorkingSetSize as f64 / (1024.0 * 1024.0),
            pmc.PrivateUsage as f64 / (1024.0 * 1024.0),
        )
    } else {
        (0.0, 0.0)
    }
}

fn mixed_payload(i: usize) -> String {
    let target = match i % 20 {
        0..=9 => 120,
        10..=14 => 2048,
        15..=17 => 8192,
        18 => 24 * 1024,
        _ => 48 * 1024,
    };
    let prefix = match i % 4 {
        0 => "cargo build --release glyph ",
        1 => "Kiểm tra tìm kiếm tiếng Việt không dấu hôm nay ",
        2 => "https://github.com/example/glyph-clipboard/pull/",
        _ => "{\"service\":\"glyph\",\"ok\":true,\"item\":",
    };
    let mut s = String::with_capacity(target + 64);
    s.push_str(prefix);
    s.push_str(&i.to_string());
    s.push(' ');
    while s.len() < target {
        s.push_str("encrypted payload segment ");
    }
    s
}

fn bench_threshold(count: usize, threshold_bytes: usize) {
    let dir = std::env::temp_dir().join(format!(
        "glyph-p2-thr-{count}-{threshold_bytes}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let (ring, _) = KeyRing::generate_new().expect("keygen");
    let mut store = GlyphStore::open_with_keyring(&dir, ring).expect("open");
    store.set_inline_threshold_bytes(threshold_bytes);

    let src = SourceApp {
        exe_name: "code.exe".into(),
        display_name: "VS Code".into(),
        window_title: Some("main.rs".into()),
    };

    let t_write = Instant::now();
    for i in 0..count {
        let text = mixed_payload(i);
        store
            .save_clip(
                SemanticKind::PlainText,
                Some(&src),
                &[FormatVariantInput {
                    kind: FormatKind::UnicodeText,
                    bytes: text.into_bytes(),
                    mime: Some("text/plain".into()),
                }],
                1_700_000_000_000 + i as i64,
            )
            .expect("save");
    }
    let write_ms = t_write.elapsed().as_secs_f64() * 1000.0;

    let blob_count = std::fs::read_dir(store.blobs_dir())
        .map(|it| it.count())
        .unwrap_or(0);
    let db_mib = std::fs::metadata(store.db_path())
        .map(|m| m.len() as f64 / (1024.0 * 1024.0))
        .unwrap_or(0.0);

    let (ws0, pb0) = mem_mib();
    let t_cold = Instant::now();
    let idx = store.build_bounded_index(count).expect("cold index");
    let cold_idx_ms = t_cold.elapsed().as_secs_f64() * 1000.0;
    let (ws1, pb1) = mem_mib();
    drop(idx);

    let t_warm = Instant::now();
    let idx2 = store.build_bounded_index(count).expect("warm index");
    let warm_idx_ms = t_warm.elapsed().as_secs_f64() * 1000.0;

    let queries = [
        SearchQuery::parse("tieng viet"),
        SearchQuery::parse("cargo build"),
        SearchQuery::parse("app:code github"),
        SearchQuery::parse("glyph"),
    ];
    let mut lats = Vec::with_capacity(40);
    for _ in 0..10 {
        for q in &queries {
            let tq = Instant::now();
            let _ = idx2.search(q, 50);
            lats.push(tq.elapsed().as_secs_f64() * 1000.0);
        }
    }
    lats.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p95 = lats[(lats.len() * 95) / 100];

    println!(
        "{:>5} | {:>5} KiB | {:>8.1} | {:>6} | {:>6.2} | {:>8.1} | {:>8.1} | {:>6.2} | {:>6.2} | {:>5.2}",
        count,
        threshold_bytes / 1024,
        write_ms,
        blob_count,
        db_mib,
        cold_idx_ms,
        warm_idx_ms,
        ws1 - ws0,
        pb1 - pb0,
        p95
    );

    drop(idx2);
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

fn main() {
    println!("=== GLYPH P2 Hybrid Storage + Encrypted Projection Benchmark ===");
    println!("Count | Threshold | WriteMs  | Blobs  | DbMiB  | ColdIdx  | WarmIdx  | WsDel  | PbDel  | P95ms");

    // 1. Threshold sweep at 1,000 items
    for &kb in &[1usize, 4, 16, 64] {
        bench_threshold(1_000, kb * 1024);
    }

    // 2. Scale test at 10K and 50K comparing 16 KiB vs 64 KiB threshold
    bench_threshold(10_000, 16 * 1024);
    bench_threshold(10_000, 64 * 1024);
    bench_threshold(50_000, 16 * 1024);
    bench_threshold(50_000, 64 * 1024);
}
