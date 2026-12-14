use crate::app::ItemNameCatalog;
use crate::backend::{build_request, find_project_paths, BackendMsg, BackendWorker, ExtractResponse};
use crate::card::{load_card, load_coordinate, KoikatsuCard};
use crate::db::{
    list_direct_subfolders, CardDatabase, CardFilterSpec, CatalogKind, FilterState,
};
use crate::renderer::SceneRenderer;
use crate::rig::{BaseRigAssets, DynamicBoneSolver, LoadedPart, PoseParams, RigAssets};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

fn decode_submesh_textures(
    submeshes: &[crate::procedural::RenderSubmesh],
    cache_dir: &Path,
    tex_cache_keys: Option<&mut std::collections::HashSet<(String, bool)>>,
) -> (usize, f64) {
    let keys = SceneRenderer::collect_submesh_tex_keys(submeshes);
    let resolve = |path: &str| -> PathBuf {
        let p = Path::new(path);
        if p.exists() {
            return p.to_path_buf();
        }
        if let Some(fname) = p.file_name() {
            let c = cache_dir.join("textures").join(fname);
            if c.exists() {
                return c;
            }
        }
        p.to_path_buf()
    };
    let mut by_resolved: HashMap<PathBuf, Vec<(String, bool)>> = HashMap::new();
    match tex_cache_keys {
        Some(cache) => {
            for (p, srgb) in keys {
                let k = (p.clone(), srgb);
                if !cache.contains(&k) {
                    let r = resolve(&p);
                    by_resolved.entry(r).or_default().push(k.clone());
                    cache.insert(k);
                }
            }
        }
        None => {
            for (p, srgb) in keys {
                let r = resolve(&p);
                by_resolved.entry(r).or_default().push((p, srgb));
            }
        }
    }
    let count = by_resolved.len();
    let t0 = Instant::now();
    if count > 0 {
        let items: Vec<(PathBuf, Vec<(String, bool)>)> = by_resolved.into_iter().collect();
        let decoded = SceneRenderer::decode_textures_parallel(items, 8192);
        std::hint::black_box(decoded.len());
    }
    (count, t0.elapsed().as_secs_f64() * 1000.0)
}

fn recv_card_resp(worker: &BackendWorker, expect_seq: u64) -> Result<ExtractResponse, String> {
    loop {
        match worker.res_rx.recv() {
            Ok(BackendMsg::Ready(r)) => {
                if r.seq == expect_seq || r.seq == 0 {
                    return Ok(r);
                }
            }
            Ok(BackendMsg::Error(e)) => return Err(e),
            Ok(_) => {}
            Err(e) => return Err(format!("channel closed: {e}")),
        }
    }
}

fn bench_card_pipeline(
    label: &str,
    card_path: &Path,
    coord_idx: usize,
    worker: &BackendWorker,
    seq: &mut u64,
    cache_dir: &Path,
    base_cache: &mut Option<Arc<BaseRigAssets>>,
    part_cache: &mut HashMap<String, Arc<LoadedPart>>,
    clear_part_cache_first: bool,
    tex_cache_keys: Option<&mut std::collections::HashSet<(String, bool)>>,
) -> Option<(KoikatsuCard, f64)> {
    if !card_path.exists() {
        println!("[SKIP] {label}: missing {}", card_path.display());
        return None;
    }
    if clear_part_cache_first {
        part_cache.clear();
    }

    let t0 = Instant::now();
    let mut card = load_card(card_path).ok()?;
    let parse_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    let me_paths = card.ensure_me_textures_cached(cache_dir);
    let me_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let t2 = Instant::now();
    *seq += 1;
    let req = build_request(&card, coord_idx, *seq);
    let req_ms = t2.elapsed().as_secs_f64() * 1000.0;

    let t3 = Instant::now();
    worker.send(req);
    let resp = match recv_card_resp(worker, *seq) {
        Ok(r) => r,
        Err(e) => {
            println!("[ERR] {label}: {e}");
            return None;
        }
    };
    let py_ms = t3.elapsed().as_secs_f64() * 1000.0;

    let t4 = Instant::now();
    let rig = RigAssets::load_from_response_cached(&resp, base_cache, part_cache).ok()?;
    let rig_ms = t4.elapsed().as_secs_f64() * 1000.0;

    let t5 = Instant::now();
    let mut solver = DynamicBoneSolver::default();
    let pose = PoseParams::default();
    let submeshes = rig.build_render_meshes_with_solver(
        &card,
        coord_idx,
        &[0u8; 9],
        true,
        card.status.shoes_type,
        true,
        true,
        &pose,
        &me_paths,
        1.0 / 60.0,
        &mut solver,
    );
    let build_ms = t5.elapsed().as_secs_f64() * 1000.0;

    let (tex_cnt, tex_ms) = decode_submesh_textures(&submeshes, cache_dir, tex_cache_keys);
    let total_ms = parse_ms + me_ms + req_ms + py_ms + rig_ms + build_ms + tex_ms;

    println!(
        "  {:<28} | parts={:3} sm={:3} tex={:3} | parse={:6.1} me={:5.1} py={:7.1} rig={:6.1} build={:6.1} texd={:6.1} | TOTAL={:7.1} ms",
        label,
        resp.parts.len(),
        submeshes.len(),
        tex_cnt,
        parse_ms,
        me_ms,
        py_ms,
        rig_ms,
        build_ms,
        tex_ms,
        total_ms
    );
    Some((card, total_ms))
}

#[test]
#[ignore]
fn perf_benchmark_suite() {
    let (script_path, real_cache) = find_project_paths();
    let abdata_dir = PathBuf::from(r"E:\koikatsu\abdata");
    let fem_dir = PathBuf::from(r"E:\koikatsu\UserData\chara\female");
    let coord_dir = PathBuf::from(r"E:\koikatsu\UserData\coordinate");

    println!("\n=========================================================================================================");
    println!("  koiRUSTsu PERFORMANCE BENCHMARK SUITE");
    println!("=========================================================================================================");

    // -------------------------------------------------------------------------
    // 1. DATABASE & BROWSER UI BENCHMARKS
    // -------------------------------------------------------------------------
    println!("\n[1] DATABASE & BROWSER UI");
    let real_db_path = real_cache.join("cards.db");
    let tmp_db_dir = std::env::temp_dir().join("koirustsu_perf_db");
    let _ = std::fs::remove_dir_all(&tmp_db_dir);
    std::fs::create_dir_all(&tmp_db_dir).unwrap();
    let tmp_db_copy = tmp_db_dir.join("cards_copy.db");
    if real_db_path.exists() {
        let _ = std::fs::copy(&real_db_path, &tmp_db_copy);
        let db = CardDatabase::open(tmp_db_copy.clone()).unwrap();

        let t0 = Instant::now();
        let cards_cached = db.load_folder_cached(&fem_dir).unwrap();
        let db_load_cards_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let blob_mb: f64 = cards_cached.iter().map(|c| c.thumb_png.len()).sum::<usize>() as f64 / (1024.0 * 1024.0);
        println!(
            "  db.load_folder_cached (Female)     : {:7.1} ms  (n={}, thumb_blobs={:.1} MB)",
            db_load_cards_ms,
            cards_cached.len(),
            blob_mb
        );

        let t0 = Instant::now();
        let cards_synced = db.sync_and_load_folder(&fem_dir, 5000).unwrap();
        let db_sync_cards_ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!(
            "  db.sync_and_load_folder (warm)     : {:7.1} ms  (n={})",
            db_sync_cards_ms,
            cards_synced.len()
        );

        let t0 = Instant::now();
        let coords_cached = db.load_coordinates_cached(&coord_dir).unwrap();
        let db_load_coords_ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!(
            "  db.load_coordinates_cached         : {:7.1} ms  (n={})",
            db_load_coords_ms,
            coords_cached.len()
        );

        let t0 = Instant::now();
        let coords_synced = db.sync_and_load_coordinates(&coord_dir, 5000).unwrap();
        let db_sync_coords_ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!(
            "  db.sync_and_load_coordinates (warm): {:7.1} ms  (n={})",
            db_sync_coords_ms,
            coords_synced.len()
        );

        // Cold indexing of 60 cards into a fresh DB
        let fresh_db = CardDatabase::open(tmp_db_dir.join("fresh.db")).unwrap();
        let t0 = Instant::now();
        let cold60 = fresh_db.sync_and_load_folder(&fem_dir, 60).unwrap();
        let db_cold60_ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!(
            "  db.sync_and_load_folder (cold 60)  : {:7.1} ms  (n={})",
            db_cold60_ms,
            cold60.len()
        );

        // UI browser frame work: list_direct_subfolders + filter across 1242 cards (x100)
        let t0 = Instant::now();
        let mut dummy = 0usize;
        for _ in 0..100 {
            let tiles = list_direct_subfolders(&fem_dir, "", &cards_cached, &[]);
            dummy += tiles.len();
        }
        let ui_subfolders_100_ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!(
            "  ui.list_direct_subfolders (x100)   : {:7.1} ms  ({:.2} ms/frame, tiles={})",
            ui_subfolders_100_ms,
            ui_subfolders_100_ms / 100.0,
            dummy / 100
        );

        let spec = CardFilterSpec::from_query_and_pills(
            "evaan -swimsuit",
            &HashMap::from([("anime".to_string(), FilterState::Exclude)]),
            &HashMap::new(),
        );
        let t0 = Instant::now();
        let mut matched = 0usize;
        for _ in 0..100 {
            for c in &cards_cached {
                if spec.matches_card(c) {
                    matched += 1;
                }
            }
        }
        let ui_filter_100_ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!(
            "  ui.filter_matches_card (x100)      : {:7.1} ms  ({:.2} ms/frame, hits={})",
            ui_filter_100_ms,
            ui_filter_100_ms / 100.0,
            matched / 100
        );

        // UI decode 24 visible thumbnails (lazy batch SQLite fetch + parallel decode matching draw_browser_tab)
        let t0 = Instant::now();
        let keys24: Vec<String> = cards_cached.iter().take(24).map(|c| c.path_key.clone()).collect();
        let blobs = db.load_thumbs_batch(CatalogKind::Cards, &keys24);
        let blob_vec: Vec<Vec<u8>> = blobs.into_values().collect();
        let decoded_n = if !blob_vec.is_empty() {
            let n_workers = std::thread::available_parallelism()
                .map(|n| n.get().clamp(2, 8))
                .unwrap_or(4)
                .min(blob_vec.len());
            let next_idx = std::sync::atomic::AtomicUsize::new(0);
            let slice = &blob_vec;
            std::thread::scope(|scope| {
                let handles: Vec<_> = (0..n_workers)
                    .map(|_| {
                        let nr = &next_idx;
                        scope.spawn(move || {
                            let mut ok = 0usize;
                            loop {
                                let i = nr.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                if i >= slice.len() {
                                    break;
                                }
                                if let Ok(im) = image::load_from_memory(&slice[i]) {
                                    let rgba = im.to_rgba8();
                                    std::hint::black_box(rgba.len());
                                    ok += 1;
                                }
                            }
                            ok
                        })
                    })
                    .collect();
                handles.into_iter().map(|h| h.join().unwrap_or(0)).sum::<usize>()
            })
        } else {
            0
        };
        let ui_thumbs24_ms = t0.elapsed().as_secs_f64() * 1000.0;
        println!(
            "  ui.decode_24_thumbnails            : {:7.1} ms  (n={})",
            ui_thumbs24_ms, decoded_n
        );
    }

    let t0 = Instant::now();
    let item_cat = ItemNameCatalog::load(&real_cache);
    let item_cat_ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!(
        "  ui.ItemNameCatalog::load           : {:7.1} ms  (vanilla={}, mods={})",
        item_cat_ms,
        item_cat.vanilla_names.len(),
        item_cat.mod_names.len()
    );

    // -------------------------------------------------------------------------
    // 2. BACKEND STARTUP, BASE RIG LOAD & ANIMATIONS
    // -------------------------------------------------------------------------
    println!("\n[2] BACKEND STARTUP, BASE RIG & ANIMATIONS");
    let lazy_path = PathBuf::from(r"C:\HDD\code\gemini antigrav\koikatsu\koiRUSTsu\Lazy.png");
    let t_spawn = Instant::now();
    let worker = BackendWorker::spawn(
        "python".to_string(),
        script_path.clone(),
        abdata_dir.clone(),
        real_cache.clone(),
    );
    let mut seq = 1u64;
    let lazy_card = load_card(&lazy_path).unwrap();
    worker.send(build_request(&lazy_card, 0, seq));
    let first_resp = recv_card_resp(&worker, seq).unwrap();
    let cold_start_first_card_ms = t_spawn.elapsed().as_secs_f64() * 1000.0;
    println!(
        "  backend.cold_spawn + first_card    : {:7.1} ms",
        cold_start_first_card_ms
    );

    let t0 = Instant::now();
    let base_rig = Arc::new(BaseRigAssets::load(&first_resp).unwrap());
    let base_rig_ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!("  rig.BaseRigAssets::load            : {:7.1} ms", base_rig_ms);

    seq += 1;
    let t0 = Instant::now();
    worker.send_list_animations(seq);
    let (n_anims, n_poses) = loop {
        if let Ok(BackendMsg::AnimationsListed {
            animations, poses, ..
        }) = worker.res_rx.recv()
        {
            break (animations.len(), poses.len());
        }
    };
    let anim_list_ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!(
        "  backend.list_animations            : {:7.1} ms  (anims={}, poses={})",
        anim_list_ms, n_anims, n_poses
    );

    // -------------------------------------------------------------------------
    // 3. WARM CACHE CARD LOADING (real cache, empty part_cache = first select in session)
    // -------------------------------------------------------------------------
    println!("\n[3] CARD LOADING — WARM DISK CACHE, COLD RAM PART_CACHE (First select in session)");
    let mut base_cache = Some(base_rig.clone());
    let mut part_cache: HashMap<String, Arc<LoadedPart>> = HashMap::new();
    let test_cards: Vec<(&str, PathBuf)> = vec![
        ("Lazy (vanilla)", lazy_path.clone()),
        (
            "Senju Tsunade (ME=21)",
            fem_dir.join(r"ModPack\Evaan\Koikatu_F_20210429092852604_Senju Tsunade_Evaan.png"),
        ),
        (
            "Isabelle (35p KCOX)",
            fem_dir.join(r"[Community]\Witchanon\Isabelle.png"),
        ),
        (
            "Kamilah Sphinx (85p)",
            fem_dir.join(r"[Community]\Zolla\Kamilah_the_Sphinx.png"),
        ),
        (
            "Chinami Iowa (193p ME=51)",
            fem_dir.join(r"[Community]\Kitbasher\Koikatu_F_20200209211313524_Chinami Iowa_Kitbasher.png"),
        ),
        (
            "Mym (155p missing mods)",
            fem_dir.join(r"[Community]\Yata\Mym_-_Dragalia_Lost_-_By_Yata_V.1.0.0.png"),
        ),
    ];

    let mut warm_disk_totals = Vec::new();
    for (lbl, p) in &test_cards {
        if let Some((_, tot)) = bench_card_pipeline(
            lbl,
            p,
            0,
            &worker,
            &mut seq,
            &real_cache,
            &mut base_cache,
            &mut part_cache,
            true,
            None,
        ) {
            warm_disk_totals.push((lbl.to_string(), tot));
        }
    }

    // -------------------------------------------------------------------------
    // 4. OUTFIT SLOT SWITCHING (Kamilah coord 0 -> 1 -> 2 -> 3, warm part_cache & LRU tex_cache)
    // -------------------------------------------------------------------------
    println!("\n[4] OUTFIT SLOT SWITCHING (Kamilah coord 0 -> 1 -> 2 -> 3, keeping part_cache & LRU tex_cache)");
    let kamilah_path = fem_dir.join(r"[Community]\Zolla\Kamilah_the_Sphinx.png");
    part_cache.clear();
    let mut lru_tex_keys = std::collections::HashSet::new();
    for cidx in 0..4usize {
        bench_card_pipeline(
            &format!("Kamilah coord {cidx}"),
            &kamilah_path,
            cidx,
            &worker,
            &mut seq,
            &real_cache,
            &mut base_cache,
            &mut part_cache,
            false,
            Some(&mut lru_tex_keys),
        );
    }

    // -------------------------------------------------------------------------
    // 5. COSTUME (.png coordinate) APPLY ONTO LAZY.PNG (warm disk cache)
    // -------------------------------------------------------------------------
    println!("\n[5] COSTUME (.png) APPLY ONTO LAZY.PNG (warm disk cache)");
    let test_coords: Vec<(&str, PathBuf)> = vec![
        ("Classical Maid A", coord_dir.join("Classical Maid A.png")),
        ("BR-Chan KKP Outing", coord_dir.join("BR-Chan KKP Outing.png")),
        (
            "ModPack KKCoordeF_221028",
            coord_dir.join(r"Female\ModPack\KKCoordeF_20211115221028152.png"),
        ),
    ];
    for (lbl, cp) in &test_coords {
        if !cp.exists() {
            println!("[SKIP] {lbl}");
            continue;
        }
        part_cache.clear();
        let mut base_c = load_card(&lazy_path).unwrap();
        let t0 = Instant::now();
        let coord = load_coordinate(cp).unwrap();
        let c_parse_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t1 = Instant::now();
        base_c.apply_coordinate(0, &coord, None);
        let me_paths = base_c.ensure_me_textures_cached(&real_cache);
        let apply_ms = t1.elapsed().as_secs_f64() * 1000.0;

        seq += 1;
        let t2 = Instant::now();
        worker.send(build_request(&base_c, 0, seq));
        let resp = recv_card_resp(&worker, seq).unwrap();
        let py_ms = t2.elapsed().as_secs_f64() * 1000.0;

        let t3 = Instant::now();
        let rig = RigAssets::load_from_response_cached(&resp, &mut base_cache, &mut part_cache).unwrap();
        let rig_ms = t3.elapsed().as_secs_f64() * 1000.0;

        let t4 = Instant::now();
        let mut solver = DynamicBoneSolver::default();
        let sm = rig.build_render_meshes_with_solver(
            &base_c,
            0,
            &[0u8; 9],
            true,
            0,
            true,
            true,
            &PoseParams::default(),
            &me_paths,
            1.0 / 60.0,
            &mut solver,
        );
        let build_ms = t4.elapsed().as_secs_f64() * 1000.0;

        let (tex_cnt, tex_ms) = decode_submesh_textures(&sm, &real_cache, None);
        let tot = c_parse_ms + apply_ms + py_ms + rig_ms + build_ms + tex_ms;
        println!(
            "  {:<28} | parts={:3} sm={:3} tex={:3} | cparse={:5.1} apply={:5.1} py={:7.1} rig={:6.1} build={:6.1} texd={:6.1} | TOTAL={:7.1} ms",
            lbl,
            resp.parts.len(),
            sm.len(),
            tex_cnt,
            c_parse_ms,
            apply_ms,
            py_ms,
            rig_ms,
            build_ms,
            tex_ms,
            tot
        );
    }

    // -------------------------------------------------------------------------
    // 6. COLD EXTRACTION (uncached parts & textures -> temp cache dir!)
    // -------------------------------------------------------------------------
    println!("\n[6] COLD EXTRACTION (uncached parts & textures from abdata + zipmods)");
    let cold_cache = std::env::temp_dir().join("koirustsu_perf_cold_cache");
    let _ = std::fs::remove_dir_all(&cold_cache);
    std::fs::create_dir_all(cold_cache.join("textures")).unwrap();
    // Copy prebuilt catalog/base files so we specifically measure card/costume extraction, not initial setup
    for fname in ["catalog.json", "mod_catalog.json", "mod_catalog.pkl", "base_female.json", "base_female.bin"] {
        let src = real_cache.join(fname);
        if src.exists() {
            let _ = std::fs::copy(&src, cold_cache.join(fname));
        }
    }
    let lut_src = real_cache.join("textures").join("Lut_Amount.png");
    if lut_src.exists() {
        let _ = std::fs::copy(&lut_src, cold_cache.join("textures").join("Lut_Amount.png"));
    }

    let cold_worker = BackendWorker::spawn(
        "python".to_string(),
        script_path.clone(),
        abdata_dir.clone(),
        cold_cache.clone(),
    );
    let mut cold_seq = 1u64;
    let mut cold_base: Option<Arc<BaseRigAssets>> = Some(base_rig.clone());
    let mut cold_parts: HashMap<String, Arc<LoadedPart>> = HashMap::new();

    // Warm up python server startup on an empty/tiny request first by timing Lazy cold, then others
    let cold_cards: Vec<(&str, PathBuf)> = vec![
        ("COLD Lazy (vanilla)", lazy_path.clone()),
        (
            "COLD Isabelle (35p)",
            fem_dir.join(r"[Community]\Witchanon\Isabelle.png"),
        ),
        (
            "COLD Kamilah (85p)",
            fem_dir.join(r"[Community]\Zolla\Kamilah_the_Sphinx.png"),
        ),
        (
            "COLD Chinami Iowa (193p)",
            fem_dir.join(r"[Community]\Kitbasher\Koikatu_F_20200209211313524_Chinami Iowa_Kitbasher.png"),
        ),
    ];
    for (lbl, p) in &cold_cards {
        bench_card_pipeline(
            lbl,
            p,
            0,
            &cold_worker,
            &mut cold_seq,
            &cold_cache,
            &mut cold_base,
            &mut cold_parts,
            true,
            None,
        );
    }

    // Cold costume extraction
    let br_coord_path = coord_dir.join("BR-Chan KKP Outing.png");
    if br_coord_path.exists() {
        let mut base_c = load_card(&lazy_path).unwrap();
        let t0 = Instant::now();
        let coord = load_coordinate(&br_coord_path).unwrap();
        base_c.apply_coordinate(0, &coord, None);
        let me_paths = base_c.ensure_me_textures_cached(&cold_cache);
        let parse_apply_ms = t0.elapsed().as_secs_f64() * 1000.0;
        cold_seq += 1;
        let t1 = Instant::now();
        cold_worker.send(build_request(&base_c, 0, cold_seq));
        let resp = recv_card_resp(&cold_worker, cold_seq).unwrap();
        let py_ms = t1.elapsed().as_secs_f64() * 1000.0;
        let t2 = Instant::now();
        cold_parts.clear();
        let rig = RigAssets::load_from_response_cached(&resp, &mut cold_base, &mut cold_parts).unwrap();
        let rig_ms = t2.elapsed().as_secs_f64() * 1000.0;
        let t3 = Instant::now();
        let mut solver = DynamicBoneSolver::default();
        let sm = rig.build_render_meshes_with_solver(
            &base_c,
            0,
            &[0u8; 9],
            true,
            0,
            true,
            true,
            &PoseParams::default(),
            &me_paths,
            1.0 / 60.0,
            &mut solver,
        );
        let build_ms = t3.elapsed().as_secs_f64() * 1000.0;
        let (tex_cnt, tex_ms) = decode_submesh_textures(&sm, &cold_cache, None);
        let tot = parse_apply_ms + py_ms + rig_ms + build_ms + tex_ms;
        println!(
            "  {:<28} | parts={:3} sm={:3} tex={:3} | parse={:6.1} py={:7.1} rig={:6.1} build={:6.1} texd={:6.1} | TOTAL={:7.1} ms",
            "COLD Costume BR-Chan",
            resp.parts.len(),
            sm.len(),
            tex_cnt,
            parse_apply_ms,
            py_ms,
            rig_ms,
            build_ms,
            tex_ms,
            tot
        );
    }

    let _ = std::fs::remove_dir_all(&tmp_db_dir);
    let _ = std::fs::remove_dir_all(&cold_cache);
    println!("=========================================================================================================\n");
}
