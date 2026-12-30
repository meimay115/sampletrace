//! 파일 이름에서 제목 짐작하기. 프로그램이나 사이트가 붙인 꼬리만 떼고, 진짜 제목일 수 있는 것은 둡니다.

use regex::Regex;
use std::sync::LazyLock;

fn re(s: &str) -> Regex {
    Regex::new(s).unwrap()
}

/// 보컬 제거기가 붙이는 `1_이름_(Vocals)`. 뒤에 모델 이름이 더 붙기도 함
static SPLIT: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)^(?:\d{1,3}_)?(.+?)_\((?:no |lead |back(?:ing)? )?(?:vocals?|instrumental|instrum|drums?|bass|other|guitar|piano|synthesizer|strings|woodwinds|brass|wind inst|no echo|echo|no reverb|reverb|dry|noise|no noise)\)(?:_[\w.\-]+)?$")
});

/// 끝에서 떼는 것들. 떼고 나면 처음부터 다시 봄
static TAILS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        // 내려받을 때 붙는 음질
        r"(?i)\s+-\s+(?:128|160|192|224|256|320)(?:\s?kbps|k)?$",
        r"(?i)[\s_]*[(\[]?\b(?:128|160|192|224|256|320)\s?kbps[)\]]?$",
        // FL Studio 가 나눠 녹음한 조각
        r"\s+-\s+Part_\d+$",
        // 영상 제목에 붙는 말
        r"(?i)\s*[(\[【]\s*official(?:\s+(?:music|lyrics?|hd|4k|audio|video|visuali[sz]er|mv|m/v))*\s*[)\]】]$",
        r"(?i)\s*[(\[【]\s*(?:mv|m/v|music video|lyrics? video)\s*[)\]】]$",
        r"(?i)\s+-?\s*official\s+(?:music\s+|lyrics?\s+)?(?:video|audio|mv|m/v)$",
        r"[\s)]\s*(?:MV|M/V)$",
        // 음 높이와 BPM 이 함께 적힌 것: _C#_180, _157_C#+40cents
        r"[\s_]+[A-G][#b♯♭]?(?:m|min|maj)?(?:[+\-]\d+cents)?_\d{2,3}(?:\s?(?i:bpm))?$",
        r"[\s_]+\d{2,3}(?:\s?(?i:bpm))?_[A-G][#b♯♭]?(?:m|min|maj)?(?:[+\-]\d+cents)?$",
        r"(?i)[\s_\-]+[(\[]?(?:bpm\s?\d{2,3}|\d{2,3}\s?bpm)[)\]]?$",
    ]
    .iter()
    .map(|s| re(s))
    .collect()
});
static HEAD: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^[(\[【]\s*(?:official\s+)?(?:mv|m/v)\s*[)\]】]\s*"));
static TRACK: LazyLock<Regex> = LazyLock::new(|| re(r"^ - \d{2} (.+)$"));

fn clean(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.trim_matches(|c: char| c == '_' || c == ' ').trim_end_matches(" -").to_string()
}

/// 제목과 아티스트의 처음 값. 아티스트는 대개 비어 있음
pub fn title(path: &str) -> (String, String) {
    let mut parts = path.rsplit(['\\', '/']);
    let file = parts.next().unwrap_or(path);
    let stem = file.rsplit_once('.').map_or(file, |x| x.0).trim();
    // 밴드캠프에서 받은 앨범: '아티스트 - 앨범' 폴더 안의 '아티스트 - 앨범 - 03 제목'
    if let Some(folder) = parts.next().filter(|f| !f.is_empty()) {
        if let (Some(rest), Some((artist, _))) = (stem.strip_prefix(folder), folder.split_once(" - ")) {
            if let Some(c) = TRACK.captures(rest) {
                return (clean(&c[1]), artist.trim().to_string());
            }
        }
    }
    let mut s = stem.to_string();
    if let Some(c) = SPLIT.captures(&s) {
        s = c[1].to_string();
    }
    'again: loop {
        for t in TAILS.iter() {
            if let Some(m) = t.find(&s) {
                // 닫는 괄호 뒤의 MV 에서는 괄호를 남김
                let keep = m.start() + s[m.start()..].starts_with(')') as usize;
                if clean(&s[..keep]).is_empty() {
                    continue;
                }
                s.truncate(keep);
                continue 'again;
            }
        }
        break;
    }
    if let Some(m) = HEAD.find(&s) {
        if !clean(&s[m.end()..]).is_empty() {
            s = s[m.end()..].to_string();
        }
    }
    let s = clean(&s);
    (if s.is_empty() { stem.to_string() } else { s }, String::new())
}

/// 같은 제목인지 견줄 때 쓰는 글자들
pub fn same_key(title: &str) -> String {
    title.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_off_what_programs_add() {
        for (a, b) in [
            ("1_Paper moon (feat. 누구ミク) - 320_(Vocals)", "Paper moon (feat. 누구ミク)"),
            ("Paper moon (feat. 누구ミク) - 320 - Part_1", "Paper moon (feat. 누구ミク)"),
            ("Night Boat - 320", "Night Boat"),
            ("1_night bus feat.nobody - some & one  (Official Music Video) - 320_(Vocals)", "night bus feat.nobody - some & one"),
            ("1_BAND7 Blue Page(파란 쪽지) MV_(Vocals)", "BAND7 Blue Page(파란 쪽지)"),
            ("1_BAND7 Blue Page(파란 쪽지)MV_(Instrumental)", "BAND7 Blue Page(파란 쪽지)"),
            ("someone - softdream_piano_C#_180", "someone - softdream_piano"),
            ("1_Mon Feb 02 2026_(Vocals)", "Mon Feb 02 2026"),
            ("radio voice BPM144", "radio voice"),
            ("2_노래_(Instrumental)_UVR-MDX-NET-Inst_HQ_3", "노래"),
            ("[MV] 누구 - 편지", "누구 - 편지"),
            ("Song [Official Video]", "Song"),
            ("Song (320kbps)", "Song"),
            ("lead_157_C#+40cents", "lead"),
        ] {
            assert_eq!(title(&format!("C:\\Downloads\\{a}.wav")).0, b);
        }
    }

    #[test]
    fn leaves_real_titles_alone() {
        for a in [
            "1999", "7 rings", "24K Magic", "99 Problems", "1_step", "2_step garage", "Room 320", "320", "Area_51", "Vitamin C", "Plan B", "808",
            "Love (Vocals)", "Song (Instrumental)", "Idol (feat. Nicki Minaj)", "Song (2019 Remaster)", "Hello - Part 2", "Another Brick in the Wall, Pt. 2",
            "4:00A.M.", "U.N. Owen was her-", "MV", "Official", "My MVP", "turn it up_44", "soft_bubble_175", "VOX001dry", "Take On Me (1985)", "Song in A_b",
            "140", "Track 128", "C#", "Bad Apple!! feat. nomico", "【東方】歌", "BPM", "120 BPM", "きらきら(仮)", "Summer '69", "snare_2",
        ] {
            assert_eq!(title(&format!("C:\\Downloads\\{a}.wav")).0, a);
        }
    }

    #[test]
    fn album_folders() {
        let p = "D:\\Musics\\누구 - 앨범 vol.1\\누구 - 앨범 vol.1 - 03 끝날 때까지..mp3";
        assert_eq!(title(p), ("끝날 때까지.".into(), "누구".into()));
        // 폴더 이름과 맞지 않으면 짐작하지 않음
        assert_eq!(title("D:\\Musics\\누구 - 앨범 - 03 끝.mp3"), ("누구 - 앨범 - 03 끝".into(), String::new()));
    }
}
