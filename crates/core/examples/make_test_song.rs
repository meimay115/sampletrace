//! 직접 만든 시험용 곡: song.zip 과 song.wav 를 폴더에 씁니다.
//! cargo run -p sampletrace-core --features testkit --example make_test_song -- 폴더

use sampletrace_core::testkit::*;
use std::f32::consts::TAU;

const RATE: u32 = 22050;

fn tone(secs: f32, bpm: f32, hz: f32) -> Vec<f32> {
    (0..(secs * RATE as f32) as usize)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let beat = t * bpm / 60.0;
            let step = [0.0f32, 3.0, 7.0, 10.0, 12.0, 7.0][(beat / 2.0) as usize % 6];
            let env = (-(beat.fract()) * 2.5).exp();
            let swell = 0.55 + 0.45 * (t * 0.37 + hz).sin();
            env * swell * 0.6 * (TAU * hz * 2f32.powf(step / 12.0) * t).sin()
        })
        .collect()
}

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("폴더"));
    std::fs::create_dir_all(&dir).unwrap();
    let song_bpm = 200.0;
    let ms = |beats: f64, bpm: f64| (beats * 60000.0 / bpm) as f32;
    let bar = 96 * 4;
    let mut b = FlpBuilder::new("26.2.3.1", song_bpm);
    b.channel(Ch::new(0, "C:\\s\\조용한 아침.wav").pitch(400))
        .channel(Ch::new(1, "C:\\s\\夜のピアノ.wav").pitch(-400).reversed())
        .channel(Ch::new(2, "C:\\s\\Paper Boat Vocals.wav").pitch(-100))
        .channel(Ch::new(3, "C:\\s\\voice01.wav"))
        .channel(Ch::new(4, "C:\\s\\kick.wav"))
        .channel(Ch::new(5, "C:\\s\\voice02.wav"))
        .channel(Ch::new(6, "C:\\s\\voice03.wav"));
    // 악기 채널은 샘플 경로가 없음
    b.channel(Ch::new(7, "").name("soft lead")).channel(Ch::new(8, "").name("round bass"));
    // 한 곡을 보컬과 반주로 나눈 것
    b.channel(Ch::new(9, "C:\\s\\1_Night Boat - 320_(Vocals).wav").pitch(200)).channel(Ch::new(10, "C:\\s\\1_Night Boat - 320_(Instrumental).wav").pitch(200));
    let step = 48u32;
    let lead: Vec<(u32, u32, u16, u16)> = [72, 75, 79, 82, 79, 75, 77, 80, 84, 80, 77, 74, 72, 70, 67, 70]
        .iter()
        .cycle()
        .take(64)
        .enumerate()
        .map(|(i, k)| (i as u32 * step, if i % 4 == 3 { step * 3 / 4 } else { step }, *k + if i >= 48 { 3 } else { 0 }, 7))
        .collect();
    let chords: Vec<(u32, u32, u16, u16)> = [[60u16, 63, 67], [56, 60, 63], [58, 62, 65], [55, 58, 62]]
        .iter()
        .enumerate()
        .flat_map(|(i, c)| c.iter().map(move |k| (i as u32 * bar * 2, bar * 2 - 12, *k, 8)))
        .collect();
    b.pattern(2, "Lead", &lead).pattern(3, "Chords", &chords);
    let mut v = vec![];
    // 16마디 이어짐 (8마디씩 잘려 있음), 180 → 200
    v.push(It::clip(0, 0, bar * 8, 2000.0, 2000.0 + ms(32.0, 180.0)));
    v.push(It::clip(0, bar * 8, bar * 8, 2000.0 + ms(32.0, 180.0), 2000.0 + ms(64.0, 180.0)));
    // 역재생 8마디, 280 → 200
    v.push(It::clip(1, bar * 8, bar * 8, 3000.0, 3000.0 + ms(32.0, 280.0)));
    // 보컬찹: 반 마디씩 여러 곳
    for i in 0..16u32 {
        let from = 1000.0 + [0.0, 9.0, 3.0, 15.0, 6.0, 9.0, 12.0, 0.0][i as usize % 8] * ms(1.0, 140.0);
        v.push(It::clip(2, bar * 16 + i * bar / 2, bar / 2, from, from + ms(2.0, 140.0)));
    }
    // 짧은 반복 1/4
    for i in 0..32u32 {
        v.push(It::clip(2, bar * 24 + i * 96, 96, 5000.0, 5000.0 + ms(1.0, 140.0)));
    }
    // 자주 쓰는 대사 둘과 한 번 나오는 대사
    for i in 0..10u32 {
        v.push(It::oneshot(if i % 3 == 0 { 5 } else { 3 }, bar * (16 + i) + bar / 2, bar / 2));
    }
    v.push(It::oneshot(6, bar * 12, bar * 2));
    for i in 0..128u32 {
        v.push(It::oneshot(4, i * 96, 48));
    }
    v.push(It::clip(9, bar * 16, bar * 8, 4000.0, 4000.0 + ms(32.0, 170.0)));
    v.push(It::clip(10, bar * 20, bar * 8, 4000.0 + ms(16.0, 170.0), 4000.0 + ms(48.0, 170.0)));
    for i in 0..3u32 {
        v.push(It::pattern(2, bar * 8 * (i + 1), bar * 8));
        v.push(It::pattern(3, bar * 8 * (i + 1), bar * 8));
    }
    b.arrangement("Arrangement", &v);
    let kick: Vec<f32> = (0..4000).map(|i| (-(i as f32) / 900.0).exp() * (i as f32 * 0.02).sin()).collect();
    let sjis = |s: &str| encoding_rs::SHIFT_JIS.encode(s).0.into_owned();
    let krs = |s: &str| encoding_rs::EUC_KR.encode(s).0.into_owned();
    let flp = b.build();
    let files: Vec<(Vec<u8>, Vec<u8>)> = vec![
        (b"song.flp".to_vec(), flp),
        (krs("조용한 아침.wav"), wav(RATE, &tone(60.0, 180.0, 220.0))),
        (sjis("夜のピアノ.wav"), wav(RATE, &tone(40.0, 280.0, 330.0))),
        (b"Paper Boat Vocals.wav".to_vec(), wav(RATE, &tone(45.0, 140.0, 440.0))),
        (b"1_Night Boat - 320_(Vocals).wav".to_vec(), wav(RATE, &tone(50.0, 170.0, 392.0))),
        (b"1_Night Boat - 320_(Instrumental).wav".to_vec(), wav(RATE, &tone(50.0, 170.0, 196.0))),
        (b"voice01.wav".to_vec(), wav(RATE, &tone(1.6, 300.0, 180.0))),
        (b"voice02.wav".to_vec(), wav(RATE, &tone(1.2, 420.0, 240.0))),
        (b"voice03.wav".to_vec(), wav(RATE, &tone(2.4, 260.0, 200.0))),
        (b"kick.wav".to_vec(), wav(RATE, &kick)),
    ];
    let refs: Vec<(&[u8], &[u8])> = files.iter().map(|(a, b)| (&a[..], &b[..])).collect();
    std::fs::write(dir.join("song.zip"), zip_raw(&refs)).unwrap();
    std::fs::write(dir.join("song.wav"), wav(RATE, &tone(32.0 * 4.0 * 60.0 / song_bpm as f32, song_bpm as f32, 110.0))).unwrap();
}
