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
    let target = match i % 10 {
        0..=4 => 120,
        5..=7 => 512,
        8 => 1024,
        _ => 4096,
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

fn run_tier(count: usize) {
    let dir = std::env::temp_dir().join(format!("glyph-p1-bench-{count}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let (ring, _) = KeyRing::generate_new().expect("keygen");
    let mut store = GlyphStore::open_with_keyring(&dir, ring).expect("open store");
    let src = SourceApp {
        exe_name: "code.exe".into(),
        display_name: "Visual Studio Code".into(),
        window_title: Some("main.rs — glyph-clipboard".into()),
    };

    let t_write = Instant::now();
    for i in 0..count {
        let text = mixed_payload(i);
        let variants = [FormatVariantInput {
            kind: FormatKind::UnicodeText,
            bytes: text.into_bytes(),
            mime: Some("text/plain".into()),
        }];
        store
            .save_clip(SemanticKind::PlainText, Some(&src), &variants, 1_700_000_000_000 + i as i64)
            .expect("save clip");
    }
    let write_ms = t_write.elapsed().as_secs_f64() * 1000.0;

    let (ws_before, pb_before) = mem_mib();
    let t_idx = Instant::now();
    let index = store.build_bounded_index(count).expect("build index");
    let idx_ms = t_idx.elapsed().as_secs_f64() * 1000.0;
    let (ws_after, pb_after) = mem_mib();

    let queries = [
        SearchQuery::parse("tieng viet"),
        SearchQuery::parse("cargo build"),
        SearchQuery::parse("app:code github"),
        SearchQuery::parse("glyph"),
    ];
    let mut latencies = Vec::with_capacity(40);
    for _ in 0..10 {
        for q in &queries {
            let tq = Instant::now();
            let _ = index.search(q, 50);
            latencies.push(tq.elapsed().as_secs_f64() * 1000.0);
        }
    }
    latencies.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p50 = latencies[latencies.len() / 2];
    let p95 = latencies[(latencies.len() * 95) / 100];

    let db_bytes = std::fs::metadata(store.db_path()).map(|m| m.len()).unwrap_or(0);
    let est_idx_mib = index.estimated_bytes() as f64 / (1024.0 * 1024.0);
    println!(
        "{:>5} | {:>8.1} | {:>8.1} | {:>8.2} | {:>9.2} | {:>9.2} | {:>9.2} | {:>5.2} | {:>5.2}",
        count,
        write_ms,
        idx_ms,
        db_bytes as f64 / (1024.0 * 1024.0),
        est_idx_mib,
        ws_after - ws_before,
        pb_after - pb_before,
        p50,
        p95
    );

    drop(index);
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

fn main() {
    println!("=== GLYPH P1 Integrated Storage + Bounded Index Benchmark (Option A, 256 B cap) ===");
    println!("Count | WriteMs  | IndexMs  | DbMiB    | EstIdxMiB | WsDeltaMB | PbDeltaMB | P50ms | P95ms");
    run_tier(1_000);
    run_tier(10_000);
    // Note: 50K encrypted blob files on NTFS creates 50K individual file entries; keep run honest & clean.
    if std::env::args().any(|a| a == "--50k") {
        run_tier(50_000);
    }
}
