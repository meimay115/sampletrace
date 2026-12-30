//! 창 없는 분석기: sampletrace-cli <zip 또는 flp> [--wav 완성곡] [--json 파일] [--all] [--trim]

use sampletrace_core::{analyze, audio, package::Package, Issue};
use std::collections::HashMap;
use std::path::PathBuf;

fn mmss(t: f64) -> String {
    format!("{}:{:02}", t as u32 / 60, t as u32 % 60)
}

/// 작업 파일로 그림이나 영상 만들기
fn draw(mode: &str, args: &[String]) -> Result<(), Issue> {
    use sampletrace_core::{engine::Engine, export::export, project::Project, scene::FPS};
    let file = PathBuf::from(&args[0]);
    let p = Project::load(&file)?;
    let ff = audio::find_ffmpeg().ok_or(Issue::new("ffmpeg_missing"))?;
    let t0 = std::time::Instant::now();
    let e = Engine::open(&ff, &p.package, &p.wav, &p.links, p.start, &|_, _| {})?;
    let table = e.table(&p, &HashMap::new());
    if mode == "start" {
        println!("{:.3}박 {}", e.start, if e.found.sure { "확실" } else { "불확실" });
        e.analysis.issues.iter().for_each(|i| println!("- {i}"));
        return Ok(());
    }
    if mode == "table" {
        for v in table.iter().filter(|v| v.show || args.len() > 1) {
            println!("{}\t{}\t{}\t{}{}", v.title, v.artist, v.label, v.file, if v.reversed { "\tR" } else { "" });
        }
        for o in p.offers(&e.analysis, &table) {
            println!("합칠지 물어볼 것: {}", o.join(" + "));
        }
        return Ok(());
    }
    let r = e.renderer(&p, &table)?;
    eprintln!("준비 {:.1}초, 줄 {}, 프레임 {}", t0.elapsed().as_secs_f64(), r.scene.rows.len(), r.scene.frames);
    let bad = r.check();
    eprintln!("재생선이 창을 벗어난 프레임: {}", bad.len());
    for (t, i, x) in bad.iter().take(10) {
        eprintln!("  {t:.2}초 {}번 줄 {x:.6}", i);
    }
    match mode {
        "still" => {
            for a in &args[2..] {
                let t: f64 = a.parse().unwrap_or(0.0);
                let o = PathBuf::from(&args[1]).join(format!("{a}.png"));
                std::fs::write(&o, r.frame_at(t).png()).map_err(|e| Issue::with("io", [e.to_string()]))?;
            }
        }
        "render" => {
            let at = |i: usize, d: usize| args.get(i).and_then(|a| a.parse::<f64>().ok()).map_or(d, |t| (t * FPS).round() as usize);
            let range = at(2, 0)..at(3, r.scene.frames).min(r.scene.frames);
            let t0 = std::time::Instant::now();
            let n = range.len();
            let to = export(&r, &ff, &e.wav, &PathBuf::from(&args[1]), range, 18, &Default::default(), &|_, _| {})?;
            eprintln!("{} {n}장 {:.1}초", to.display(), t0.elapsed().as_secs_f64());
        }
        _ => {}
    }
    Ok(())
}

fn run() -> Result<(), Issue> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(m @ ("still" | "render" | "check" | "table" | "start")) = args.first().map(String::as_str) {
        if args.len() < if matches!(m, "check" | "table" | "start") { 2 } else { 3 } {
            eprintln!("쓰는 법: sampletrace-cli still <작업.json> <폴더> <초>... | render <작업.json> <mp4> [부터 까지] | check <작업.json> | table <작업.json> | start <작업.json>");
            std::process::exit(2);
        }
        return draw(m, &args[1..]);
    }
    let (mut input, mut wav, mut json, mut all, mut trim) = (None, None, None, false, false);
    let mut it = std::env::args_os().skip(1);
    while let Some(a) = it.next() {
        match a.to_str() {
            Some("--wav") => wav = it.next().map(PathBuf::from),
            Some("--json") => json = it.next().map(PathBuf::from),
            Some("--all") => all = true,
            Some("--trim") => trim = true,
            _ => input = Some(PathBuf::from(a)),
        }
    }
    let Some(input) = input else {
        eprintln!("쓰는 법: sampletrace-cli <zip 또는 flp> [--wav 완성곡] [--json 결과파일] [--all] [--trim]");
        std::process::exit(2);
    };
    let mut p = Package::open(&input)?;
    let mut extra = std::mem::take(&mut p.issues);
    let ff = audio::find_ffmpeg();
    let mut sounds = HashMap::new();
    let tmp = std::env::temp_dir().join(format!("sampletrace-{}", std::process::id()));
    if p.has_files() || wav.is_some() {
        match &ff {
            None => extra.push(Issue::new("ffmpeg_missing")),
            Some(ff) => {
                let _ = std::fs::create_dir_all(&tmp);
                let mut paths: Vec<String> = p.members.keys().cloned().collect();
                paths.sort();
                for path in paths {
                    match p.extract(&path, &tmp).and_then(|f| audio::Sound::load(ff, &f)) {
                        Ok(s) => {
                            sounds.insert(path, s);
                        }
                        Err(e) => extra.push(e),
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    let lengths = sounds.iter().map(|(k, v)| (k.clone(), v.secs())).collect();
    let mut a = analyze::analyze(&p.flp, &lengths);
    if trim {
        for s in &mut a.samples {
            if let Some(x) = sounds.get(&s.path) {
                analyze::trim_silence(s, x, p.flp.tempo);
            }
        }
    }
    if let (Some(w), Some(ff)) = (&wav, &ff) {
        a.check_length(audio::Sound::load(ff, w)?.secs());
    }
    a.issues.extend(extra);

    println!("{}  FL {}  {} BPM  {:.1}박  {:.1}초", p.flp_name, a.version, a.bpm, a.beats, a.secs);
    println!("{:>6} {:>7} {:>5} {:>5} {:>4}  {:<22} 파일", "처음", "피치", "클립", "뺌", "역", "원래 BPM");
    for s in &a.samples {
        // 짧은 원샷은 기본으로 숨김
        let longest = s.clips.iter().map(|c| c.t1 - c.t0).fold(0.0, f64::max);
        if !all && s.length.unwrap_or(longest) < 3.0 {
            continue;
        }
        let bpm: Vec<String> = s.tempos.iter().take(3).map(|t| {
            let half = if t.song < a.bpm { format!("→{}", t.song) } else { String::new() };
            format!("{:.1}{half}({}s)", t.orig, t.secs.round())
        }).collect();
        println!(
            "{:>6} {:>+7.2} {:>5} {:>5} {:>4}  {:<22} {}",
            mmss(s.first), s.pitch as f64 / 100.0, s.clips.len(), s.muted, if s.reversed { "R" } else { "" }, bpm.join(" "), s.file
        );
    }
    if !a.off.is_empty() {
        println!("꺼진 채널: {}", a.off.join(", "));
    }
    for i in &a.issues {
        println!("- {i}");
    }
    if let Some(j) = json {
        std::fs::write(&j, serde_json::to_string_pretty(&a).unwrap()).map_err(|e| Issue::with("io", [e.to_string()]))?;
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
